#!/usr/bin/env node
// Puts the in-browser toolchain in public/playground/:
//   uni.wasm  the Uni compiler, built for wasm32-wasip1 (`rustup target add wasm32-wasip1`)
//   clang/    Clang and LLD built for WebAssembly, copied from @yowasp/clang
// Neither is committed: they are build output, about 9 MB and 100 MB before compression.
//
// Cloudflare serves no file over 25 MiB, and Clang's llvm.core.wasm alone is about 74 MB. So every
// file over PACK_OVER is gzipped and cut into parts of at most PART_SIZE (llvm.core.wasm.gz.0, .1,
// ...), listed in clang/packed.json. src/scripts/uni-worker.js joins and unzips them in the browser.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
import zlib from 'node:zlib';

const PACK_OVER = 8 * 1024 * 1024;
const PART_SIZE = 20 * 1024 * 1024;
const HOST_LIMIT = 25 * 1024 * 1024;

const here = path.dirname(fileURLToPath(import.meta.url));
const site = path.resolve(here, '..');
const compiler = path.resolve(site, '../compiler');
const out = path.join(site, 'public/playground');
fs.rmSync(path.join(out, 'clang'), { recursive: true, force: true });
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
const packed = {};
for (const f of fs.readdirSync(path.join(out, 'clang'))) {
	const file = path.join(out, 'clang', f);
	if (fs.statSync(file).size <= PACK_OVER) continue;
	const gz = zlib.gzipSync(fs.readFileSync(file), { level: 9 });
	const parts = Math.ceil(gz.length / PART_SIZE);
	for (let i = 0; i < parts; i++) fs.writeFileSync(`${file}.gz.${i}`, gz.subarray(i * PART_SIZE, (i + 1) * PART_SIZE));
	fs.rmSync(file);
	packed[f] = { parts, type: f.endsWith('.wasm') ? 'application/wasm' : 'application/octet-stream' };
}
fs.writeFileSync(path.join(out, 'clang/packed.json'), JSON.stringify(packed, null, '\t') + '\n');
// The WASI stand-in headers.
for (const name of ['uni-wasi.h', 'spawn.h', 'netdb.h', 'sys/wait.h']) {
	const to = path.join(out, 'wasi', name);
	fs.mkdirSync(path.dirname(to), { recursive: true });
	fs.copyFileSync(path.join(site, 'wasi', name), to);
}
const size = (p) => fs.statSync(p).size;
const total = fs.readdirSync(path.join(out, 'clang')).reduce((n, f) => n + size(path.join(out, 'clang', f)), 0);
const tooBig = [];
const walk = (dir) => {
	for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
		const p = path.join(dir, e.name);
		if (e.isDirectory()) walk(p);
		else if (size(p) > HOST_LIMIT) tooBig.push(path.relative(out, p));
	}
};
walk(out);
if (tooBig.length) throw new Error(`over Cloudflare's 25 MiB limit for one file: ${tooBig.join(', ')}`);
console.log(`public/playground: uni.wasm ${(size(path.join(out, 'uni.wasm')) / 1e6).toFixed(1)} MB, clang/ ${(total / 1e6).toFixed(0)} MB`);
