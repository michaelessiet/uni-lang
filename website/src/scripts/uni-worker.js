// Runs Uni entirely in the browser, in three steps:
//   1. the Uni compiler (built for WebAssembly) turns the program into C,
//   2. Clang (also WebAssembly, from @yowasp/clang) compiles that C to a WebAssembly program,
//   3. the program runs here with a small in-memory WASI system.
// Nothing is sent to a server. The page terminates this worker to stop a program that runs too long.
import { WASI, File, OpenFile, ConsoleStdout, PreopenDirectory, Directory } from '@bjorn3/browser_wasi_shim';

const BASE = new URL('/playground/', self.location.origin);
const CFLAGS = [
	'--target=wasm32-wasip1', '-O1',
	'-mllvm', '-wasm-enable-sjlj', '-lsetjmp',
	'-D_WASI_EMULATED_SIGNAL', '-lwasi-emulated-signal',
	'-D_WASI_EMULATED_PROCESS_CLOCKS', '-lwasi-emulated-process-clocks',
	'-D_WASI_EMULATED_GETPID', '-lwasi-emulated-getpid',
	'-D_WASI_EMULATED_MMAN', '-lwasi-emulated-mman',
	'-Iwasi', '-include', 'wasi/uni-wasi.h',
	'-lm', '-w', '-Wl,-z,stack-size=8388608',
];
// The stand-in headers from wasi/ (see wasi/README.md), passed to Clang as files.
const WASI_HEADERS = ['uni-wasi.h', 'spawn.h', 'netdb.h', 'sys/wait.h'];
const OUTPUT_LIMIT = 1 << 20;
const enc = new TextEncoder();
const dec = new TextDecoder();
const ANSI = /\x1b\[[0-9;]*m/g;

let uniModule;
let clang;
let headers;

// The stand-in headers from wasi/ (see wasi/README.md), as a file tree for Clang.
async function wasiTree() {
	if (!headers) {
		const tree = {};
		for (const name of WASI_HEADERS) {
			const res = await fetch(new URL(`wasi/${name}`, BASE));
			if (!res.ok) throw new Error(`could not load ${name} (${res.status})`);
			const parts = name.split('/');
			let dir = tree;
			for (const p of parts.slice(0, -1)) dir = dir[p] ??= {};
			dir[parts.at(-1)] = await res.text();
		}
		headers = { wasi: tree };
	}
	return headers;
}

function post(msg) { self.postMessage(msg); }

async function loadUni() {
	if (!uniModule) {
		post({ type: 'status', text: 'Loading the Uni compiler' });
		const res = await fetch(new URL('uni.wasm', BASE));
		if (!res.ok) throw new Error(`could not load the Uni compiler (${res.status})`);
		uniModule = await WebAssembly.compileStreaming(res);
	}
	return uniModule;
}

// Clang's biggest files are stored gzipped and cut into parts, because Cloudflare serves no file
// over 25 MiB (see scripts/build-playground.mjs). clang/packed.json lists them. This makes `fetch`
// of such a file download its parts at once, join them and unzip them, so @yowasp/clang sees the
// whole file. It must run before bundle.js loads, because the bundle keeps the `fetch` it finds.
async function unpackClangFiles() {
	const realFetch = self.fetch.bind(self);
	const res = await realFetch(new URL('clang/packed.json', BASE));
	if (!res.ok) return;
	const packed = await res.json();
	const clangDir = new URL('clang/', BASE).href;
	self.fetch = (input, init) => {
		const url = new URL(input instanceof Request ? input.url : input, self.location.href).href;
		const name = url.startsWith(clangDir) ? url.slice(clangDir.length) : null;
		const info = name && Object.hasOwn(packed, name) ? packed[name] : null;
		if (!info) return realFetch(input, init);
		const parts = Array.from({ length: info.parts }, (_, i) => realFetch(new URL(`${name}.gz.${i}`, clangDir), init));
		let i = 0;
		let reader = null;
		const joined = new ReadableStream({
			async pull(controller) {
				try {
					while (i < parts.length) {
						if (!reader) {
							const part = await parts[i];
							if (!part.ok) throw new Error(`could not load ${name} part ${i} (${part.status})`);
							reader = part.body.getReader();
						}
						const { done, value } = await reader.read();
						if (!done) { controller.enqueue(value); return; }
						reader = null;
						i++;
					}
					controller.close();
				} catch (e) {
					controller.error(e);
				}
			},
		});
		return Promise.resolve(new Response(joined.pipeThrough(new DecompressionStream('gzip')), { headers: { 'content-type': info.type } }));
	};
}

async function loadClang() {
	if (!clang) {
		post({ type: 'status', text: 'Loading the C compiler' });
		await unpackClangFiles();
		const mod = await import(/* @vite-ignore */ new URL('clang/bundle.js', BASE).href);
		clang = mod.commands.clang;
	}
	return clang;
}

class Stop extends Error {}

// Runs the Uni compiler with `args`, in a directory holding `files`. Returns exit code, output and the directory.
async function uni(args, files) {
	const module = await loadUni();
	const dir = new PreopenDirectory('/work', new Map(Object.entries(files).map(([n, t]) => [n, new File(enc.encode(t))])));
	let out = '';
	const sink = new ConsoleStdout((b) => { out += dec.decode(b, { stream: true }); });
	const wasi = new WASI(['uni', ...args], ['HOME=/work', 'NO_COLOR=1', 'TERM=dumb'], [new OpenFile(new File([])), sink, sink, dir], { debug: false });
	const inst = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: wasi.wasiImport });
	let code;
	try { code = wasi.start(inst); } catch (e) { code = 101; out += `\ninternal compiler error: ${e.message}\n`; }
	return { code, out: out.replace(ANSI, ''), dir: dir.dir };
}

function readFile(dir, name) {
	const f = dir.contents.get(name);
	return f ? f.data : null;
}

async function compile(source) {
	post({ type: 'status', text: 'Compiling' });
	const front = await uni(['build', '--emit-c', '/work/main.uni', '-o', '/work/main.c'], { 'main.uni': source });
	const c = readFile(front.dir, 'main.c');
	if (front.code !== 0 || !c) return { ok: false, stage: 'uni', diagnostics: front.out, code: front.code };
	const cc = await loadClang();
	let ccOut = '';
	const collect = (b) => { if (b) ccOut += dec.decode(b, { stream: true }); };
	try {
		const files = await cc([...CFLAGS, 'main.c', '-o', 'main.wasm'], { 'main.c': c, ...(await wasiTree()) }, {
			stdout: collect, stderr: collect,
			fetchProgress: ({ totalLength, doneLength }) => {
				post({ type: 'progress', done: doneLength, total: totalLength });
			},
		});
		return { ok: true, wasm: files['main.wasm'], c: dec.decode(c), warnings: front.out };
	} catch (e) {
		return { ok: false, stage: 'c', diagnostics: ccOut || String(e.message || e), c: dec.decode(c) };
	}
}

async function run(wasmBytes, stdin) {
	post({ type: 'status', text: 'Running' });
	let size = 0;
	const write = (stream) => new ConsoleStdout((b) => {
		size += b.byteLength;
		if (size > OUTPUT_LIMIT) throw new Stop('output limit');
		post({ type: 'out', stream, text: dec.decode(b) });
	});
	const wasi = new WASI(['main'], ['NO_COLOR=1'], [new OpenFile(new File(enc.encode(stdin || ''))), write('stdout'), write('stderr'), new PreopenDirectory('/', new Map([['tmp', new Directory(new Map())]]))], { debug: false });
	const module = await WebAssembly.compile(wasmBytes);
	const inst = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: wasi.wasiImport });
	const t = performance.now();
	try {
		const exit = wasi.start(inst);
		return { exit, ms: performance.now() - t };
	} catch (e) {
		if (e instanceof Stop) return { exit: 1, ms: performance.now() - t, note: 'Stopped: the program printed more than 1 MB.' };
		return { exit: 134, ms: performance.now() - t, note: `The program crashed (${e.message}).` };
	}
}

self.onmessage = async ({ data }) => {
	const { id, action, source, stdin } = data;
	try {
		if (action === 'check') {
			const r = await uni(['check', '--json', '/work/main.uni'], { 'main.uni': source });
			post({ type: 'done', id, action, exit: r.code, json: r.out });
			return;
		}
		if (action === 'format') {
			const r = await uni(['fmt', '/work/main.uni'], { 'main.uni': source });
			const f = readFile(r.dir, 'main.uni');
			post({ type: 'done', id, action, exit: r.code, source: f ? dec.decode(f) : source, diagnostics: r.out });
			return;
		}
		const built = await compile(source);
		if (!built.ok) { post({ type: 'done', id, action, ...built, wasm: undefined }); return; }
		if (action === 'emit-c') { post({ type: 'done', id, action, ok: true, c: built.c }); return; }
		const result = await run(built.wasm, stdin);
		post({ type: 'done', id, action, ok: true, c: built.c, warnings: built.warnings, ...result });
	} catch (e) {
		post({ type: 'done', id, action, ok: false, stage: 'internal', diagnostics: String(e && e.message || e) });
	}
};
