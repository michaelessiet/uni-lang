#!/usr/bin/env node
// Puts the in-browser toolchain in public/playground/:
//   uni.wasm  the Uni compiler, built for wasm32-wasip1 (`rustup target add wasm32-wasip1`)
//   clang/    Clang and LLD built for WebAssembly, copied from @yowasp/clang
// Neither is committed: they are build output, about 9 MB and 100 MB before compression.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';

const here = path.dirname(fileURLToPath(import.meta.url));
const site = path.resolve(here, '..');
const compiler = path.resolve(site, '../compiler');
const out = path.join(site, 'public/playground');
fs.mkdirSync(path.join(out, 'clang'), { recursive: true });

const wasm = process.env.UNI_WASM ?? path.join(compiler, 'target/wasm32-wasip1/release/uni.wasm');
if (!process.env.UNI_WASM) {
	console.log('building the compiler for WebAssembly (cargo build --release --target wasm32-wasip1)...');
	execFileSync('cargo', ['build', '--release', '--target', 'wasm32-wasip1', '--bin', 'uni'], { cwd: compiler, stdio: 'inherit' });
}
fs.copyFileSync(wasm, path.join(out, 'uni.wasm'));

const require = createRequire(import.meta.url);
const gen = path.dirname(require.resolve('@yowasp/clang'));
for (const f of fs.readdirSync(gen)) {
	if (f === 'bundle.js' || f.endsWith('.wasm') || f.endsWith('.tar')) fs.copyFileSync(path.join(gen, f), path.join(out, 'clang', f));
}
// The WASI stand-in headers.
for (const name of ['uni-wasi.h', 'spawn.h', 'netdb.h', 'sys/wait.h']) {
	const to = path.join(out, 'wasi', name);
	fs.mkdirSync(path.dirname(to), { recursive: true });
	fs.copyFileSync(path.join(site, 'wasi', name), to);
}
const size = (p) => fs.statSync(p).size;
const total = fs.readdirSync(path.join(out, 'clang')).reduce((n, f) => n + size(path.join(out, 'clang', f)), 0);
console.log(`public/playground: uni.wasm ${(size(path.join(out, 'uni.wasm')) / 1e6).toFixed(1)} MB, clang/ ${(total / 1e6).toFixed(0)} MB`);
