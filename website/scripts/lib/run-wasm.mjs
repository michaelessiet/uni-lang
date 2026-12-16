#!/usr/bin/env node
// Runs a WebAssembly program with the same WASI shim the browser uses, so a build-time check
// exercises the same path a reader's Run button does.  node run-wasm.mjs PROGRAM.wasm
import fs from 'node:fs';
import { WASI, File, OpenFile, ConsoleStdout, PreopenDirectory, Directory } from '@bjorn3/browser_wasi_shim';

const bytes = fs.readFileSync(process.argv[2]);
const out = new ConsoleStdout((b) => process.stdout.write(Buffer.from(b)));
const err = new ConsoleStdout((b) => process.stderr.write(Buffer.from(b)));
const wasi = new WASI(['main'], ['NO_COLOR=1'], [new OpenFile(new File([])), out, err, new PreopenDirectory("/", new Map([["tmp", new Directory(new Map())]]))], { debug: false });
const module = await WebAssembly.compile(bytes);
const inst = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: wasi.wasiImport });
let code;
try {
	code = wasi.start(inst);
} catch (e) {
	process.stderr.write(`crashed: ${e.message}\n`);
	code = 134;
}
process.exitCode = code;
