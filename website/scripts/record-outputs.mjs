#!/usr/bin/env node
// Runs every runnable Uni code block on the site and records what it prints, so pages can show
// the output before anyone presses Run, and checks that the in-browser runner gives the same.
//
//   node scripts/record-outputs.mjs           record into src/generated/outputs.json
//   node scripts/record-outputs.mjs --check   also fail if a page's written output disagrees,
//                                             or a block fails to compile
//   --no-browser                              skip the WebAssembly comparison (faster)
//
// A block is runnable when it is ```uni, has `fn main(`, and its meta has no `norun`
// (see src/plugins/runnable.mjs). Results are cached by the code's hash and the compiler's version.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { isRunnable, codeHash } from '../src/plugins/runnable.mjs';
import { findUni } from './sync-content.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const site = path.resolve(here, '..');
const docs = path.join(site, 'src/content/docs');
const outFile = path.join(site, 'src/generated/outputs.json');
const check = process.argv.includes('--check');
const HANDWRITTEN = ['start/', 'learn/', 'agents/', 'index.'];
const browser = !process.argv.includes('--no-browser');
const uni = findUni();
const version = execFileSync(uni, ['--version']).toString().trim();

function walk(dir) {
	return fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
		const p = path.join(dir, e.name);
		return e.isDirectory() ? walk(p) : /\.mdx?$/.test(e.name) ? [p] : [];
	});
}

/** Code blocks in a Markdown file, each with the plain block that follows it, if any. */
export function blocks(text) {
	const found = [];
	const re = /^([ \t]*)(`{3,}|~{3,})([\w-]*)([^\n]*)\n([\s\S]*?)\n\1\2[ \t]*$/gm;
	let m;
	while ((m = re.exec(text))) {
		const indent = m[1].replace(/\n/g, '');
		const code = m[5].split('\n').map((l) => (l.startsWith(indent) ? l.slice(indent.length) : l)).join('\n');
		found.push({ lang: m[3], meta: m[4].trim(), code, start: m.index, end: re.lastIndex });
	}
	for (let i = 0; i < found.length; i++) {
		const next = found[i + 1];
		if (next && /^(text|plaintext|txt|console)?$/.test(next.lang) && /^\s*$/.test(text.slice(found[i].end, next.start).replace(/(output|prints|it prints|this prints)[^\n]*:/gi, ''))) {
			found[i].written = next.code;
		}
	}
	return found;
}

const old = fs.existsSync(outFile) ? JSON.parse(fs.readFileSync(outFile, 'utf8')) : {};
function saveProgress() {
	fs.mkdirSync(path.dirname(outFile), { recursive: true });
	fs.writeFileSync(outFile, JSON.stringify({ ...old, ...result }, null, '\t') + '\n');
}
const result = {};
const problems = [];
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'uni-outputs-'));
let toolchain = null;
let ran = 0;
let cached = 0;

for (const file of walk(docs).sort()) {
	const rel = path.relative(docs, file);
	for (const b of blocks(fs.readFileSync(file, 'utf8'))) {
		if (!isRunnable(b.lang, b.code, b.meta)) continue;
		const hash = codeHash(b.code);
		let rec = result[hash] ?? (old[hash]?.version === version && (!browser || old[hash].browser !== undefined) ? old[hash] : null);
		if (rec) cached++;
		else {
			ran++;
			const src = path.join(tmp, 'main.uni');
			fs.writeFileSync(src, b.code.trim() + '\n');
			const r = spawnSync(uni, ['run', src], { cwd: tmp, encoding: 'utf8', timeout: 20000, input: '' });
			rec = { version, page: rel, stdout: r.stdout ?? '', stderr: (r.stderr ?? '').replace(/\x1b\[[0-9;]*m/g, '').replaceAll(tmp + '/', ''), exit: r.status ?? 124 };
			if (browser) {
				rec.browser = false;
				const c = spawnSync(uni, ['build', '--emit-c', src, '-o', path.join(tmp, 'main.c')], { encoding: 'utf8' });
				if (c.status === 0) {
					toolchain ??= await import('./lib/wasm-toolchain.mjs');
					const built = await toolchain.compileC(fs.readFileSync(path.join(tmp, 'main.c'), 'utf8'));
					if (built.ok) {
						fs.writeFileSync(path.join(tmp, 'main.wasm'), built.wasm);
						const w = spawnSync(process.execPath, ['--no-warnings', path.join(here, 'lib/run-wasm.mjs'), path.join(tmp, 'main.wasm')], { encoding: 'utf8', timeout: 20000 });
						rec.browser = w.stdout === rec.stdout && (w.status ?? 124) === rec.exit;
						if (!rec.browser) rec.browserNote = `in WebAssembly: exit ${w.status}, ${w.stdout === rec.stdout ? 'same' : 'different'} output`;
					} else rec.browserNote = built.log.split('\n').find((l) => /error/.test(l)) ?? 'C compile failed';
				}
			}
			// Save as we go, so an interrupted run keeps what it recorded (it is the cache next time).
			result[hash] = rec;
			if (ran % 5 === 0) saveProgress();
		}
		rec.page = rel;
		result[hash] = rec;
		// Only the handwritten pages promise that their programs run and their written output is exact.
		if (!HANDWRITTEN.some((d) => rel.startsWith(d))) continue;
		if (rec.exit !== 0 && !/\b(panic|exit|error)\b/i.test(b.code)) problems.push(`${rel}: a runnable block exits with ${rec.exit}: ${rec.stderr.split('\n')[0]}`);
		if (b.written != null && b.written.trim() !== (rec.stdout + rec.stderr).trim() && b.written.trim() !== rec.stdout.trim()) {
			problems.push(`${rel}: the output written after a block differs from what it prints:\n--- written\n${b.written.trim()}\n--- printed\n${(rec.stdout + rec.stderr).trim()}`);
		}
	}
}

fs.mkdirSync(path.dirname(outFile), { recursive: true });
fs.writeFileSync(outFile, JSON.stringify(result, null, '\t') + '\n');
const all = Object.values(result);
const failing = check ? problems : [];
console.log(`${all.length} runnable blocks (${ran} run, ${cached} cached); ${all.filter((r) => r.exit !== 0).length} exit non-zero; ${browser ? all.filter((r) => r.browser).length + ' run the same in the browser' : 'browser not checked'}`);
for (const p of problems) console.log(`\n${p}`);
fs.rmSync(tmp, { recursive: true, force: true });
if (check && problems.length) process.exit(1);
