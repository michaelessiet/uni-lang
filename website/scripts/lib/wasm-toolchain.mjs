// The in-browser toolchain, driven from Node: Uni's C goes through @yowasp/clang to WebAssembly.
// The flags must match src/scripts/uni-worker.js.
import fs from 'node:fs';
import { commands } from '@yowasp/clang';

export const CFLAGS = [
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
export const WASI_HEADERS = ['uni-wasi.h', 'spawn.h', 'netdb.h', 'sys/wait.h'];

/** Compiles C text to a WebAssembly program. Returns { ok, wasm, log }. */
export async function compileC(cText) {
	let log = '';
	const collect = (b) => { if (b) log += Buffer.from(b).toString(); };
	try {
		const files = await commands.clang([...CFLAGS, 'main.c', '-o', 'main.wasm'], { 'main.c': cText, ...wasiTree() }, { stdout: collect, stderr: collect, fetchProgress: () => {} });
		return { ok: true, wasm: files['main.wasm'], log };
	} catch (e) {
		return { ok: false, log: log || String(e.message || e) };
	}
}

/** The wasi/ folder as a file tree for Clang. */
export function wasiTree(read = (name) => fs.readFileSync(new URL(`../../wasi/${name}`, import.meta.url), 'utf8')) {
	const tree = {};
	for (const name of WASI_HEADERS) {
		const parts = name.split('/');
		let dir = tree;
		for (const p of parts.slice(0, -1)) dir = dir[p] ??= {};
		dir[parts.at(-1)] = read(name);
	}
	return { wasi: tree };
}
