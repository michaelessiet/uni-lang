package dev.uni.net;

import android.os.ParcelFileDescriptor;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;
import android.system.StructPollfd;
import java.io.ByteArrayInputStream;
import java.io.FileDescriptor;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.security.KeyStore;
import java.security.cert.Certificate;
import java.security.cert.CertificateException;
import java.security.cert.CertificateExpiredException;
import java.security.cert.CertificateFactory;
import java.security.cert.CertificateNotYetValidException;
import java.security.cert.X509Certificate;
import javax.net.ssl.HttpsURLConnection;
import javax.net.ssl.SSLContext;
import javax.net.ssl.SSLEngine;
import javax.net.ssl.SSLEngineResult;
import javax.net.ssl.SSLEngineResult.HandshakeStatus;
import javax.net.ssl.SSLParameters;
import javax.net.ssl.SSLPeerUnverifiedException;
import javax.net.ssl.TrustManager;
import javax.net.ssl.TrustManagerFactory;
import javax.net.ssl.X509ExtendedTrustManager;

/**
 * A TLS client session of a Uni program in an Android app: Android has no OpenSSL that a program
 * may load, and its own TLS (Conscrypt, which Android keeps up to date) is Java's. The runtime
 * (compiler/src/runtime_std.h, `UNI_JAVA_TLS`) gives a session two descriptors, the socket to the
 * server and one end of a pair whose other end the program reads and writes as plain text; a
 * thread here relays between them through an `SSLEngine` until either side is done.
 *
 * Compiled into compiler/src/android_tls_dex.h by make_dex.sh.
 */
final class UniTls extends Thread {
    /** The handshake ended: `state` 1 and the protocol agreed on, or 2 and why it failed. */
    static native void settled(long session, int state, String what);
    /** The session's thread is done with it, its descriptors closed. */
    static native void ended(long session);

    final ParcelFileDescriptor server, program;
    final long session;
    final String host;
    final int check;
    final byte[] trusted;
    final boolean only;
    final String protocols;

    boolean shaken;
    SSLEngine engine;
    /* From the server, to the server, for the program, from the program. Each is filled at its
     * position and drained from its start. */
    ByteBuffer in, out, plain, typed;

    UniTls(int server, int program, long session, String host, int check, byte[] trusted, boolean only, String protocols) {
        super("uni tls");
        this.server = ParcelFileDescriptor.adoptFd(server);
        this.program = ParcelFileDescriptor.adoptFd(program);
        this.session = session;
        this.host = host;
        this.check = check;
        this.trusted = trusted;
        this.only = only;
        this.protocols = protocols;
    }

    /** From the runtime: `check` is 0 for any certificate, 1 for one from a trusted issuer, 2
     * also for `host`; `trusted` PEM certificates, trusted alone (`only`) or beside the
     * system's, or null; `protocols` those offered, separated by commas, or null. */
    static void open(int server, int program, long session, String host, int check, byte[] trusted, boolean only, String protocols) {
        UniTls t = new UniTls(server, program, session, host, check, trusted, only, protocols);
        t.setDaemon(true);
        t.start();
    }

    @Override
    public void run() {
        String why = null;
        try {
            engine = engine();
            relay();
            if (!shaken) why = "the connection was closed during the handshake";
        } catch (Exception e) {
            why = reason(e);
            goodbye();
        } finally {
            if (!shaken) settled(session, 2, why);
            close(server);
            close(program);
            ended(session);
        }
    }

    /** Tells the server that the session ends here, as far as it goes: why, in TLS's own alert,
     * after what of the handshake it was still to be sent. */
    void goodbye() {
        try {
            if (out == null) return;
            engine.closeOutbound();
            for (int i = 0; i < 4 && !engine.isOutboundDone(); i++) {
                if (!wrap()) break;
            }
            drain(out, server.getFileDescriptor());
        } catch (Exception e) {
            /* The server finds the connection closed. */
        }
    }

    static void close(ParcelFileDescriptor f) {
        try {
            f.close();
        } catch (IOException e) {
            /* It is gone either way. */
        }
    }

    /* ---- The session. */

    SSLEngine engine() throws Exception {
        TrustManager[] trust = null;
        if (check == 0) trust = new TrustManager[] {new Anyone()};
        else if (trusted != null) {
            X509ExtendedTrustManager given = managers(given(trusted));
            trust = new TrustManager[] {only ? given : new Either(managers(null), given)};
        }
        SSLContext context = SSLContext.getInstance("TLS");
        context.init(null, trust, null);
        SSLEngine e = address(host) ? context.createSSLEngine() : context.createSSLEngine(host, 443);
        e.setUseClientMode(true);
        java.util.ArrayList<String> versions = new java.util.ArrayList<String>();
        for (String v : e.getSupportedProtocols()) {
            if (v.equals("TLSv1.2") || v.equals("TLSv1.3")) versions.add(v);
        }
        e.setEnabledProtocols(versions.toArray(new String[0]));
        SSLParameters p = e.getSSLParameters();
        /* Later than the classes this is compiled with: Android 7's, and Android 10's. */
        if (check >= 2 && !address(host)) SSLParameters.class.getMethod("setEndpointIdentificationAlgorithm", String.class).invoke(p, "HTTPS");
        if (protocols != null) SSLParameters.class.getMethod("setApplicationProtocols", String[].class).invoke(p, (Object) protocols.split(","));
        e.setSSLParameters(p);
        return e;
    }

    /** Whether `host` is an address rather than a name: it is not sent. */
    static boolean address(String host) {
        if (host.indexOf(':') >= 0) return true;
        int dots = 0;
        for (int i = 0; i < host.length(); i++) {
            char c = host.charAt(i);
            if (c == '.') dots++;
            else if (c < '0' || c > '9') return false;
        }
        return dots == 3;
    }

    static KeyStore given(byte[] pem) throws Exception {
        KeyStore store = KeyStore.getInstance(KeyStore.getDefaultType());
        store.load(null, null);
        int n = 0;
        String text = new String(pem, "ISO-8859-1");
        CertificateFactory factory = CertificateFactory.getInstance("X.509");
        final String begin = "-----BEGIN CERTIFICATE-----", end = "-----END CERTIFICATE-----";
        for (int at = text.indexOf(begin); at >= 0; at = text.indexOf(begin, at + 1)) {
            int stop = text.indexOf(end, at);
            if (stop < 0) break;
            byte[] one = text.substring(at, stop + end.length()).getBytes("ISO-8859-1");
            for (Certificate c : factory.generateCertificates(new ByteArrayInputStream(one))) store.setCertificateEntry("given" + n++, c);
        }
        if (n == 0) throw new CertificateException("the trusted certificates given hold none");
        return store;
    }

    static X509ExtendedTrustManager managers(KeyStore store) throws Exception {
        TrustManagerFactory f = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());
        f.init(store);
        for (TrustManager m : f.getTrustManagers()) {
            if (m instanceof X509ExtendedTrustManager) return (X509ExtendedTrustManager) m;
        }
        throw new CertificateException("this system checks no certificates");
    }

    /** The certificate is to be for the host, by its name or its address: checked here whatever
     * the trust manager checked, before anything of the program's is sent. */
    void named() throws Exception {
        if (check < 2) return;
        if (!HttpsURLConnection.getDefaultHostnameVerifier().verify(host, engine.getSession())) throw new SSLPeerUnverifiedException(host);
    }

    /** Why a session failed: OpenSSL's words where it has the same reason, so that a program
     * reads the same on every system. */
    String reason(Throwable e) {
        String said = null;
        for (Throwable t = e; t != null && t != t.getCause(); t = t.getCause()) {
            if (t instanceof SSLPeerUnverifiedException) return address(host) ? "IP address mismatch" : "hostname mismatch";
            if (t instanceof CertificateExpiredException) return "certificate has expired";
            if (t instanceof CertificateNotYetValidException) return "certificate is not yet valid";
            if (t instanceof CertificateException || t instanceof java.security.cert.CertPathValidatorException) {
                String m = t.getMessage();
                /* Conscrypt's own check of the host: in words of its own that changed over time. */
                if (m != null && (m.contains("not verified") || m.contains("subjectAltNames"))) return address(host) ? "IP address mismatch" : "hostname mismatch";
                said = "the certificate is not trusted: " + (m != null ? m : "no reason given");
            }
        }
        if (said != null) return said;
        return e.getMessage() != null ? e.getMessage() : e.getClass().getName();
    }

    /* ---- The relay. */

    /** Writes what `b` holds to `to`, as much as it takes now. */
    static boolean drain(ByteBuffer b, FileDescriptor to) throws ErrnoException, IOException {
        if (b.position() == 0) return false;
        b.flip();
        try {
            return Os.write(to, b) > 0;
        } catch (ErrnoException e) {
            if (e.errno != OsConstants.EAGAIN && e.errno != OsConstants.EINTR) throw e;
            return false;
        } finally {
            b.compact();
        }
    }

    /** Reads what `from` has now into `b`: how much, 0 for nothing yet, or -1 at its end. */
    static int fill(ByteBuffer b, FileDescriptor from) throws ErrnoException, IOException {
        try {
            int n = Os.read(from, b);
            return n == 0 ? -1 : n;
        } catch (ErrnoException e) {
            if (e.errno == OsConstants.EAGAIN || e.errno == OsConstants.EINTR) return 0;
            if (e.errno == OsConstants.ECONNRESET) return -1;
            throw e;
        }
    }

    static ByteBuffer bigger(ByteBuffer b) {
        ByteBuffer more = ByteBuffer.allocateDirect(b.capacity() * 2);
        b.flip();
        more.put(b);
        return more;
    }

    void relay() throws Exception {
        int packet = engine.getSession().getPacketBufferSize(), text = engine.getSession().getApplicationBufferSize();
        in = ByteBuffer.allocateDirect(packet * 2);
        out = ByteBuffer.allocateDirect(packet * 2);
        plain = ByteBuffer.allocateDirect(text * 2);
        typed = ByteBuffer.allocateDirect(text);
        FileDescriptor net = server.getFileDescriptor(), app = program.getFileDescriptor();
        /* The server has said all it will; the program has; what each of them said last has been
         * passed on; the program has closed its end. */
        boolean heard = false, said = false, passedOn = false, closedOut = false, gone = false;
        engine.beginHandshake();
        StructPollfd onNet = new StructPollfd(), onApp = new StructPollfd();
        onNet.fd = net;
        onApp.fd = app;
        while (true) {
            boolean moved = true;
            while (moved) {
                moved = drain(out, net);
                if (!gone) {
                    try {
                        moved |= drain(plain, app);
                    } catch (ErrnoException e) {
                        gone = said = true;
                        plain.clear();
                    }
                }
                HandshakeStatus s = engine.getHandshakeStatus();
                if (s == HandshakeStatus.NEED_TASK) {
                    Runnable task;
                    while ((task = engine.getDelegatedTask()) != null) task.run();
                    moved = true;
                    continue;
                }
                if (!shaken && (s == HandshakeStatus.NOT_HANDSHAKING || s == HandshakeStatus.FINISHED)) {
                    named();
                    shaken = true;
                    String agreed = "";
                    if (protocols != null) {
                        Object p = SSLEngine.class.getMethod("getApplicationProtocol").invoke(engine);
                        if (p != null) agreed = (String) p;
                    }
                    settled(session, 1, agreed);
                    moved = true;
                }
                if (in.position() > 0 && !heard && s != HandshakeStatus.NEED_WRAP) {
                    in.flip();
                    SSLEngineResult r = engine.unwrap(in, plain);
                    in.compact();
                    switch (r.getStatus()) {
                        case CLOSED:
                            /* Once our own goodbye has been said, Conscrypt answers this of any
                             * record that held none of the server's text. */
                            if (engine.isInboundDone() || !in.hasRemaining()) heard = true;
                            moved |= heard || r.bytesConsumed() > 0 || r.bytesProduced() > 0;
                            break;
                        case BUFFER_OVERFLOW:
                            if (plain.position() == 0) {
                                plain = bigger(plain);
                                moved = true;
                            }
                            break;
                        case BUFFER_UNDERFLOW: if (!in.hasRemaining()) in = bigger(in); break;
                        default: moved |= r.bytesConsumed() > 0 || r.bytesProduced() > 0;
                    }
                    s = engine.getHandshakeStatus();
                }
                if (said && typed.position() == 0 && !closedOut) {
                    closedOut = true;
                    engine.closeOutbound();
                    s = engine.getHandshakeStatus();
                    if (s != HandshakeStatus.NEED_WRAP) moved |= wrap();
                }
                if (s == HandshakeStatus.NEED_WRAP || (shaken && typed.position() > 0)) moved |= wrap();
            }
            if (heard && plain.position() == 0 && !passedOn) {
                passedOn = true;
                if (!gone) shutdown(app);
            }
            boolean sent = closedOut && out.position() == 0;
            if ((sent && passedOn) || (gone && (sent || !shaken))) return;
            onNet.events = (short) ((!heard && in.hasRemaining() ? OsConstants.POLLIN : 0) | (out.position() > 0 ? OsConstants.POLLOUT : 0));
            onApp.events = (short) ((shaken && !said && typed.hasRemaining() ? OsConstants.POLLIN : 0) | (plain.position() > 0 && !gone ? OsConstants.POLLOUT : 0));
            onNet.revents = onApp.revents = 0;
            /* Nothing more is wanted of a side that only says it is done, again and again. */
            StructPollfd[] watched = gone ? new StructPollfd[] {onNet} : onNet.events == 0 ? new StructPollfd[] {onApp} : new StructPollfd[] {onNet, onApp};
            try {
                Os.poll(watched, gone ? 2000 : -1);
            } catch (ErrnoException e) {
                if (e.errno == OsConstants.EINTR) continue;
                throw e;
            }
            if (gone && onNet.revents == 0) return;
            if ((onNet.revents & (OsConstants.POLLIN | OsConstants.POLLHUP | OsConstants.POLLERR)) != 0 && !heard && in.hasRemaining()) {
                int n = fill(in, net);
                if (n < 0) {
                    if (!shaken) return;
                    /* Without TLS's own goodbye, as many servers end; what came is whole records. */
                    heard = true;
                }
            }
            if (!gone && onApp.revents != 0) {
                if (shaken && !said && typed.hasRemaining() && fill(typed, app) < 0) said = true;
                if ((onApp.revents & (OsConstants.POLLHUP | OsConstants.POLLERR)) != 0) {
                    /* The program closed it: what it wrote before still goes out. */
                    if (!shaken) return;
                    while (!said && typed.hasRemaining()) {
                        int n = fill(typed, app);
                        if (n < 0) said = true;
                        if (n == 0) break;
                    }
                    if (said) {
                        gone = true;
                        plain.clear();
                    }
                }
            }
        }
    }

    /** Encrypts what the program wrote, or the handshake's next message. */
    boolean wrap() throws Exception {
        typed.flip();
        SSLEngineResult r;
        try {
            r = engine.wrap(typed, out);
        } finally {
            typed.compact();
        }
        if (r.getStatus() == SSLEngineResult.Status.BUFFER_OVERFLOW) {
            if (out.position() > 0) return false;
            out = bigger(out);
            return true;
        }
        /* The session is over, and what the program still writes goes nowhere. */
        if (r.getStatus() == SSLEngineResult.Status.CLOSED) typed.clear();
        return r.bytesConsumed() > 0 || r.bytesProduced() > 0;
    }

    static void shutdown(FileDescriptor f) {
        try {
            Os.shutdown(f, OsConstants.SHUT_WR);
        } catch (ErrnoException e) {
            /* The program has gone. */
        }
    }

    /** Any certificate, as a program that asked for no check has it. */
    static final class Anyone extends X509ExtendedTrustManager {
        public void checkClientTrusted(X509Certificate[] c, String a) {}
        public void checkServerTrusted(X509Certificate[] c, String a) {}
        public void checkClientTrusted(X509Certificate[] c, String a, java.net.Socket s) {}
        public void checkServerTrusted(X509Certificate[] c, String a, java.net.Socket s) {}
        public void checkClientTrusted(X509Certificate[] c, String a, SSLEngine e) {}
        public void checkServerTrusted(X509Certificate[] c, String a, SSLEngine e) {}
        public X509Certificate[] getAcceptedIssuers() {
            return new X509Certificate[0];
        }
    }

    /** One the system trusts, or else one the given certificates vouch for. */
    static final class Either extends X509ExtendedTrustManager {
        final X509ExtendedTrustManager system, given;

        Either(X509ExtendedTrustManager system, X509ExtendedTrustManager given) {
            this.system = system;
            this.given = given;
        }

        public void checkServerTrusted(X509Certificate[] c, String a, SSLEngine e) throws CertificateException {
            try {
                system.checkServerTrusted(c, a, e);
            } catch (CertificateException no) {
                given.checkServerTrusted(c, a, e);
            }
        }

        public void checkServerTrusted(X509Certificate[] c, String a) throws CertificateException {
            try {
                system.checkServerTrusted(c, a);
            } catch (CertificateException no) {
                given.checkServerTrusted(c, a);
            }
        }

        public void checkServerTrusted(X509Certificate[] c, String a, java.net.Socket s) throws CertificateException {
            checkServerTrusted(c, a);
        }

        public void checkClientTrusted(X509Certificate[] c, String a) throws CertificateException {
            throw new CertificateException("a client checks servers only");
        }

        public void checkClientTrusted(X509Certificate[] c, String a, java.net.Socket s) throws CertificateException {
            checkClientTrusted(c, a);
        }

        public void checkClientTrusted(X509Certificate[] c, String a, SSLEngine e) throws CertificateException {
            checkClientTrusted(c, a);
        }

        public X509Certificate[] getAcceptedIssuers() {
            return system.getAcceptedIssuers();
        }
    }
}
