// A minimal Language Server Protocol client over a child process's standard input and output,
// for the smoke test: enough to send requests and wait for answers and notifications.
'use strict';

const cp = require('child_process');

function start(command, args) {
    const child = cp.spawn(command, args, { stdio: ['pipe', 'pipe', 'pipe'] });
    let buffer = Buffer.alloc(0);
    let nextId = 0;
    let stderr = '';
    const pending = new Map();
    const notifications = [];
    const listeners = [];
    const exited = new Promise((resolve) => child.on('exit', (code) => resolve(code)));
    const failed = new Promise((_, reject) => child.on('error', reject));
    failed.catch(() => {});
    child.stderr.on('data', (d) => (stderr += d));

    child.stdout.on('data', (data) => {
        buffer = Buffer.concat([buffer, data]);
        for (;;) {
            const head = buffer.indexOf('\r\n\r\n');
            if (head < 0) return;
            const length = /Content-Length: (\d+)/i.exec(buffer.slice(0, head).toString('ascii'));
            if (!length) throw new Error('a message without Content-Length');
            const end = head + 4 + Number(length[1]);
            if (buffer.length < end) return;
            const message = JSON.parse(buffer.slice(head + 4, end).toString('utf8'));
            buffer = buffer.slice(end);
            if (message.id !== undefined && pending.has(message.id)) {
                pending.get(message.id)(message);
                pending.delete(message.id);
            } else if (message.method) {
                notifications.push(message);
                listeners.slice().forEach((l) => l(message));
            }
        }
    });

    const send = (message) => {
        const text = JSON.stringify({ jsonrpc: '2.0', ...message });
        child.stdin.write(`Content-Length: ${Buffer.byteLength(text)}\r\n\r\n${text}`);
    };
    const within = (promise, what, ms = 10000) =>
        Promise.race([
            promise,
            failed,
            new Promise((_, reject) => setTimeout(() => reject(new Error(`no answer to ${what} within ${ms} ms; stderr: ${stderr}`)), ms).unref()),
        ]);

    return {
        request(method, params) {
            const id = ++nextId;
            const answer = new Promise((resolve) => pending.set(id, resolve));
            send({ id, method, params });
            return within(answer, method).then((message) => {
                if (message.error) throw new Error(`${method}: ${JSON.stringify(message.error)}`);
                return message.result;
            });
        },
        notify(method, params) {
            send({ method, params });
        },
        // The first notification of a method that `accept` takes, already received or still to come.
        waitFor(method, accept = () => true) {
            const seen = notifications.find((n) => n.method === method && accept(n.params));
            if (seen) return Promise.resolve(seen.params);
            return within(
                new Promise((resolve) => {
                    const listener = (n) => {
                        if (n.method !== method || !accept(n.params)) return;
                        listeners.splice(listeners.indexOf(listener), 1);
                        resolve(n.params);
                    };
                    listeners.push(listener);
                }),
                method
            );
        },
        exited: () => within(exited, 'exit'),
        kill: () => child.kill(),
    };
}

module.exports = { start };
