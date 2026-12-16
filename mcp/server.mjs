#!/usr/bin/env node
// uni-docs: an MCP server for the Uni language, with no dependencies beyond Node 18.
//
// It gives AI agents the documentation (search, read, list, the standard library's API, error
// codes) and the compiler (check, run, test, format) as tools. It speaks the Model Context
// Protocol over standard input and output, one JSON-RPC message per line.
//
// Where the docs come from, in order:
//   1. UNI_DOCS_INDEX: a docs-index.json file or URL (the site serves one at /docs-index.json)
//   2. website/dist/docs-index.json in this repository, after `npm run build` in website/
//   3. the Markdown in this repository: website/src/content/docs, docs/ and SPEC.md
//   4. UNI_DOCS_URL: the docs site, whose /docs-index.json is fetched
// The compiler is UNI_BIN, else `uni` on PATH, else compiler/target/release/uni here.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const VERSION = '0.1.0';
const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '..');

// ---------- the compiler ----------

function findUni() {
	if (process.env.UNI_BIN) return process.env.UNI_BIN;
	const probe = spawnSync(process.platform === 'win32' ? 'where' : 'which', ['uni'], { encoding: 'utf8' });
	if (probe.status === 0 && probe.stdout.trim()) return probe.stdout.trim().split('\n')[0];
	const local = path.join(repo, 'compiler/target/release/uni');
	return fs.existsSync(local) ? local : null;
}
const UNI = findUni();

const NO_UNI = 'The `uni` command was not found. Install Uni (https://github.com/michaelessiet/uni-lang#install), put it on PATH, or set UNI_BIN to its path.';

function runUni(args, { cwd, input = '', timeoutMs = 20000 } = {}) {
	return new Promise((resolve) => {
		if (!UNI) return resolve({ exit: -1, stdout: '', stderr: NO_UNI, missing: true });
		// Its own process group, so a time limit stops the program `uni run` started too.
		const child = spawn(UNI, args, { cwd, detached: process.platform !== 'win32', env: { ...process.env, NO_COLOR: '1', TERM: 'dumb' } });
		let stdout = '', stderr = '', size = 0, timedOut = false;
		const LIMIT = 200_000;
		const take = (which) => (b) => {
			size += b.length;
			if (size > LIMIT) return;
			if (which === 'out') stdout += b; else stderr += b;
		};
		child.stdout.on('data', take('out'));
		child.stderr.on('data', take('err'));
		const timer = setTimeout(() => {
			timedOut = true;
			try { process.kill(-child.pid, 'SIGKILL'); } catch { child.kill('SIGKILL'); }
		}, timeoutMs);
		child.on('error', (e) => { clearTimeout(timer); resolve({ exit: -1, stdout, stderr: String(e.message) }); });
		child.on('close', (code) => {
			clearTimeout(timer);
			if (size > LIMIT) stderr += `\n[output cut at ${LIMIT} bytes]`;
			resolve({ exit: timedOut ? 124 : code ?? -1, stdout, stderr, timedOut });
		});
		child.stdin.end(input);
	});
}

// A throwaway folder with main.uni (and a uni.toml, so imports resolve inside it).
function workspace(code, name = 'main.uni') {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'uni-mcp-'));
	fs.writeFileSync(path.join(dir, 'uni.toml'), '[package]\nname = "scratch"\nversion = "0.1.0"\n');
	fs.writeFileSync(path.join(dir, name), code.endsWith('\n') ? code : code + '\n');
	return { dir, file: path.join(dir, name), done: () => fs.rmSync(dir, { recursive: true, force: true }) };
}

function jsonLines(text) {
	const out = [];
	for (const line of text.split('\n')) {
		const t = line.trim();
		if (!t.startsWith('{')) continue;
		try { out.push(JSON.parse(t)); } catch { /* not JSON */ }
	}
	return out;
}

// ---------- the docs ----------

let docsPromise = null;
function docs() {
	docsPromise ??= loadDocs().catch((e) => {
		docsPromise = null;
		throw e;
	});
	return docsPromise;
}

function frontmatter(text) {
	const m = text.match(/^---\n([\s\S]*?)\n---\n?/);
	if (!m) return { data: {}, body: text };
	const data = {};
	for (const line of m[1].split('\n')) {
		const kv = line.match(/^(title|description):\s*(.*)$/);
		if (kv) data[kv[1]] = kv[2].replace(/^["']|["']$/g, '').replace(/\\"/g, '"');
	}
	return { data, body: text.slice(m[0].length) };
}

function walk(dir, out = []) {
	if (!fs.existsSync(dir)) return out;
	for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
		const p = path.join(dir, e.name);
		if (e.isDirectory()) walk(p, out);
		else if (/\.mdx?$/.test(e.name)) out.push(p);
	}
	return out;
}

function pageFromFile(file, root, prefix = '') {
	const { data, body } = frontmatter(fs.readFileSync(file, 'utf8'));
	let id = prefix + path.relative(root, file).replace(/\\/g, '/').replace(/\.mdx?$/, '');
	id = id.replace(/(^|\/)index$/, '').replace(/^README$/, '');
	const title = data.title || (body.match(/^#\s+(.+)$/m) || [])[1] || id;
	return {
		url: id ? `/${id.toLowerCase()}/` : '/',
		title,
		description: data.description || '',
		section: id.split('/')[0] || '',
		markdown: `# ${title}\n\n${data.description ? `> ${data.description}\n\n` : ''}${body.replace(/^import\s.+$/gm, '').trim()}\n`,
	};
}

function fromRepo() {
	const site = path.join(repo, 'website/src/content/docs');
	const pages = walk(site)
		.filter((f) => !/project\/(decisions|proposals)\//.test(f))
		.map((f) => pageFromFile(f, site));
	const have = new Set(pages.map((p) => p.section));
	// The reference and std pages are generated from these by the site's sync step; read them
	// directly when that has not run.
	if (!have.has('std')) for (const f of walk(path.join(repo, 'docs/std'))) pages.push(pageFromFile(f, path.join(repo, 'docs/std'), 'std/'));
	if (!have.has('guides')) for (const f of walk(path.join(repo, 'docs/guide'))) pages.push(pageFromFile(f, path.join(repo, 'docs/guide'), 'guides/'));
	if (!have.has('reference') && fs.existsSync(path.join(repo, 'SPEC.md'))) {
		const spec = fs.readFileSync(path.join(repo, 'SPEC.md'), 'utf8');
		const parts = spec.split(/^(?=## )/m);
		for (const part of parts.slice(1)) {
			const title = part.match(/^## (.+)$/m)[1].trim();
			const slug = title.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
			pages.push({ url: `/reference/language/${slug}/`, title, description: '', section: 'reference', markdown: part });
		}
	}
	return pages;
}

async function fetchJson(url) {
	const r = await fetch(url);
	if (!r.ok) throw new Error(`${url}: HTTP ${r.status}`);
	return r.json();
}

async function loadDocs() {
	const env = process.env.UNI_DOCS_INDEX;
	if (env) {
		const data = /^https?:/.test(env) ? await fetchJson(env) : JSON.parse(fs.readFileSync(env, 'utf8'));
		return { pages: data.pages, source: env };
	}
	const built = path.join(repo, 'website/dist/docs-index.json');
	if (fs.existsSync(built)) return { pages: JSON.parse(fs.readFileSync(built, 'utf8')).pages, source: built };
	const local = fromRepo();
	if (local.length) return { pages: local, source: repo };
	if (process.env.UNI_DOCS_URL) {
		const url = process.env.UNI_DOCS_URL.replace(/\/$/, '') + '/docs-index.json';
		return { pages: (await fetchJson(url)).pages, source: url };
	}
	throw new Error('No Uni docs found. Run this server from a clone of uni-lang, or set UNI_DOCS_INDEX or UNI_DOCS_URL.');
}

function normalizePath(p) {
	let s = String(p || '').trim();
	s = s.replace(/^https?:\/\/[^/]+/, '').replace(/[?#].*$/, '').replace(/\.md$/, '').replace(/\/index$/, '');
	s = '/' + s.replace(/^\/+|\/+$/g, '');
	return s === '/' ? '/' : s.toLowerCase() + '/';
}

const words = (s) => (s.toLowerCase().match(/[a-z0-9_.]+/g) || []).filter((w) => w.length > 1);

function search(pages, query, limit) {
	const terms = [...new Set(words(query))];
	if (!terms.length) return [];
	const phrase = query.toLowerCase().trim();
	const scored = [];
	for (const p of pages) {
		const title = p.title.toLowerCase(), desc = (p.description || '').toLowerCase(), body = p.markdown.toLowerCase();
		let score = 0, hit = 0;
		for (const t of terms) {
			let s = 0;
			if (title.includes(t)) s += 6;
			if (p.url.includes(t)) s += 4;
			if (desc.includes(t)) s += 3;
			let n = 0, i = -1;
			while ((i = body.indexOf(t, i + 1)) !== -1 && n < 50) n++;
			if (n) s += 1 + Math.log2(1 + n);
			if (s) hit++;
			score += s;
		}
		if (!hit) continue;
		score *= hit / terms.length;
		if (phrase.length > 3 && body.includes(phrase)) score += 5;
		if (phrase.length > 3 && title.includes(phrase)) score += 8;
		scored.push({ p, score });
	}
	scored.sort((a, b) => b.score - a.score);
	return scored.slice(0, limit).map(({ p }) => ({ url: p.url, title: p.title, description: p.description, snippet: snippet(p.markdown, terms) }));
}

function snippet(text, terms) {
	const lower = text.toLowerCase();
	let at = -1;
	for (const t of terms) { const i = lower.indexOf(t, 20); if (i !== -1 && (at === -1 || i < at)) at = i; }
	if (at === -1) at = 0;
	const start = Math.max(0, at - 120);
	return (start > 0 ? '…' : '') + text.slice(start, start + 320).replace(/\s+/g, ' ').trim() + '…';
}

// ---------- the standard library's API ----------

let apiPromise = null;
async function stdApi() {
	apiPromise ??= (async () => {
		for (const f of [path.join(repo, 'website/dist/std-api.json'), path.join(repo, 'website/src/generated/std-api.json')]) {
			if (fs.existsSync(f)) return JSON.parse(fs.readFileSync(f, 'utf8'));
		}
		const out = fs.mkdtempSync(path.join(os.tmpdir(), 'uni-mcp-doc-'));
		const r = await runUni(['doc', '--std', '--format', 'json', '-o', out], { timeoutMs: 60000 });
		const file = path.join(out, 'docs.json');
		if (r.exit !== 0 || !fs.existsSync(file)) throw new Error(r.missing ? NO_UNI : `uni doc failed: ${r.stderr}`);
		const data = JSON.parse(fs.readFileSync(file, 'utf8'));
		fs.rmSync(out, { recursive: true, force: true });
		return data;
	})().catch((e) => { apiPromise = null; throw e; });
	return apiPromise;
}

// ---------- tools ----------

const str = (description) => ({ type: 'string', description });
const int = (description) => ({ type: 'integer', description });

const TOOLS = [
	{
		name: 'search_docs',
		description: 'Search the Uni documentation (guides, lessons, language reference, standard library, tools, error codes). Returns the best pages with a snippet; read one with read_doc.',
		inputSchema: { type: 'object', properties: { query: str('Words to look for, such as "optional chaining" or "json parse"'), limit: int('How many results, 1 to 20 (default 8)') }, required: ['query'] },
		annotations: { readOnlyHint: true },
	},
	{
		name: 'read_doc',
		description: 'Read one documentation page as Markdown, by its path ("/std/json/", "learn/optionals", or a full docs URL). Long pages come in parts: pass offset to continue.',
		inputSchema: { type: 'object', properties: { path: str('The page path or URL'), offset: int('Character to start from (default 0)') }, required: ['path'] },
		annotations: { readOnlyHint: true },
	},
	{
		name: 'list_docs',
		description: 'List documentation pages with their titles, optionally only one section: start, learn, guides, reference, std, tools, examples, agents.',
		inputSchema: { type: 'object', properties: { section: str('A section to list, such as "std"') } },
		annotations: { readOnlyHint: true },
	},
	{
		name: 'std_api',
		description: 'Look up the Uni standard library API. With no module: every module and its summary. With a module: its items and signatures. With a module and a name: that item in full.',
		inputSchema: { type: 'object', properties: { module: str('Module name, such as "json" or "http"'), name: str('Item name, such as "parse" or "Server"') } },
		annotations: { readOnlyHint: true },
	},
	{
		name: 'explain_error',
		description: 'Explain a Uni compiler error or warning code (such as E0303 or W0001): what it means, with a wrong and a right example.',
		inputSchema: { type: 'object', properties: { code: str('The code, such as "E0303"') }, required: ['code'] },
		annotations: { readOnlyHint: true },
	},
	{
		name: 'check_code',
		description: 'Type-check Uni source without running it. Returns the diagnostics as JSON objects with code, message, line, column and machine-applicable fixes.',
		inputSchema: { type: 'object', properties: { code: str('The Uni source of one file') }, required: ['code'] },
		annotations: { readOnlyHint: true },
	},
	{
		name: 'run_code',
		description: 'Build and run a Uni program (one file with fn main) on this machine in a debug build, and return its output and exit code. Runs with a time limit, in a temporary folder.',
		inputSchema: {
			type: 'object',
			properties: {
				code: str('The Uni source, with fn main'),
				stdin: str('Text for standard input'),
				args: { type: 'array', items: { type: 'string' }, description: 'Command-line arguments' },
				timeout_ms: int('Time limit in milliseconds, up to 120000 (default 20000)'),
			},
			required: ['code'],
		},
		annotations: { readOnlyHint: false, destructiveHint: false, openWorldHint: true },
	},
	{
		name: 'test_code',
		description: 'Run the `test` blocks in a Uni file and return each result (name, ok or failed, output).',
		inputSchema: { type: 'object', properties: { code: str('The Uni source with test blocks'), filter: str('Only tests whose name contains this') }, required: ['code'] },
		annotations: { readOnlyHint: false, destructiveHint: false, openWorldHint: true },
	},
	{
		name: 'format_code',
		description: 'Format Uni source in the one standard style (uni fmt) and return it.',
		inputSchema: { type: 'object', properties: { code: str('The Uni source') }, required: ['code'] },
		annotations: { readOnlyHint: true },
	},
];

const text = (t, isError = false) => ({ content: [{ type: 'text', text: t }], isError });

const HANDLERS = {
	async search_docs({ query, limit = 8 }) {
		const { pages } = await docs();
		const results = search(pages, String(query), Math.min(Math.max(1, limit | 0 || 8), 20));
		if (!results.length) return text(`No pages match "${query}". Try other words, or list_docs.`);
		return text(results.map((r, i) => `${i + 1}. ${r.title} (${r.url})\n   ${r.description ? r.description + '\n   ' : ''}${r.snippet}`).join('\n\n'));
	},
	async read_doc({ path: p, offset = 0 }) {
		const { pages } = await docs();
		const want = normalizePath(p);
		const page = pages.find((x) => normalizePath(x.url) === want) || pages.find((x) => normalizePath(x.url).endsWith(want === '/' ? '\u0000' : want));
		if (!page) {
			const near = search(pages, String(p).replace(/[/_-]+/g, ' '), 5).map((r) => `${r.title} (${r.url})`);
			return text(`No page at ${want}.${near.length ? ' Did you mean:\n' + near.join('\n') : ''}`, true);
		}
		const MAX = 24000;
		const start = Math.max(0, offset | 0);
		const part = page.markdown.slice(start, start + MAX);
		const more = start + MAX < page.markdown.length ? `\n\n[Page continues: call read_doc with offset ${start + MAX}.]` : '';
		return text(`URL: ${page.url}\n\n${part}${more}`);
	},
	async list_docs({ section } = {}) {
		const { pages, source } = await docs();
		const list = pages.filter((p) => !section || p.section === section || p.url.startsWith(`/${section}/`));
		if (!list.length) return text(`No pages in section "${section}". Sections: ${[...new Set(pages.map((p) => p.section).filter(Boolean))].join(', ')}.`, true);
		return text(`${list.length} pages (from ${source}):\n` + list.map((p) => `${p.url}  ${p.title}`).join('\n'));
	},
	async std_api({ module, name } = {}) {
		const api = await stdApi();
		if (!module) return text(api.modules.map((m) => `${m.name}${m.experimental ? ' (experimental)' : ''}: ${m.summary || ''}`).join('\n'));
		const m = api.modules.find((x) => x.name === module);
		if (!m) return text(`No module "${module}". Modules: ${api.modules.map((x) => x.name).join(', ')}. Built-in modules such as fs, io, os, math and time are documented in read_doc /std/NAME/.`, true);
		const flat = [];
		for (const it of m.items) { flat.push(it); for (const mem of it.members || []) flat.push({ ...mem, name: `${it.name}.${mem.name}` }); }
		if (!name) return text(`${m.name}: ${m.summary || ''}\n\n` + m.items.map((it) => `${it.signature}${it.doc ? `\n    ${it.doc.split('\n')[0]}` : ''}${(it.members || []).map((x) => `\n    ${x.signature}`).join('')}`).join('\n\n'));
		const hits = flat.filter((x) => x.name === name || x.name.endsWith('.' + name));
		if (!hits.length) return text(`No item "${name}" in ${module}.`, true);
		return text(hits.map((x) => `${x.signature}\n\n${x.doc || '(no documentation)'}`).join('\n\n---\n\n'));
	},
	async explain_error({ code }) {
		const c = String(code).trim().toUpperCase();
		if (!/^[EW]\d{4}$/.test(c)) return text('Give a code such as E0303 or W0001.', true);
		const r = await runUni(['explain', c]);
		if (r.exit === 0) return text(r.stdout.trim());
		const { pages } = await docs();
		const page = pages.find((p) => normalizePath(p.url) === `/tools/errors/${c.toLowerCase()}/`);
		if (page) return text(page.markdown);
		return text(r.missing ? NO_UNI : (r.stderr || r.stdout).trim() || `No explanation for ${c}.`, true);
	},
	async check_code({ code }) {
		const ws = workspace(String(code));
		try {
			const r = await runUni(['check', '--json', ws.file], { cwd: ws.dir });
			if (r.missing) return text(NO_UNI, true);
			const diags = jsonLines(r.stdout + '\n' + r.stderr).map((d) => ({ ...d, file: 'main.uni', related: d.related?.map((x) => ({ ...x, file: 'main.uni' })), fixes: d.fixes?.map((f) => ({ ...f, edits: f.edits?.map((e) => ({ ...e, file: 'main.uni' })) })) }));
			if (!diags.length && r.exit === 0) return text('No problems.');
			return text(JSON.stringify(diags, null, 1), diags.some((d) => d.severity === 'error'));
		} finally { ws.done(); }
	},
	async run_code({ code, stdin = '', args = [], timeout_ms = 20000 }) {
		const ws = workspace(String(code));
		try {
			const r = await runUni(['run', ws.file, ...args.map(String)], { cwd: ws.dir, input: String(stdin), timeoutMs: Math.min(Math.max(1000, timeout_ms | 0), 120000) });
			if (r.missing) return text(NO_UNI, true);
			const parts = [`exit code: ${r.exit}${r.timedOut ? ' (stopped: time limit)' : ''}`];
			if (r.stdout) parts.push(`stdout:\n${r.stdout.replaceAll(ws.dir + '/', '')}`);
			if (r.stderr) parts.push(`stderr:\n${r.stderr.replaceAll(ws.dir + '/', '')}`);
			return text(parts.join('\n\n'), r.exit !== 0);
		} finally { ws.done(); }
	},
	async test_code({ code, filter }) {
		const ws = workspace(String(code));
		try {
			const r = await runUni(['test', ws.file, '--format', 'json', ...(filter ? ['--filter', String(filter)] : [])], { cwd: ws.dir, timeoutMs: 120000 });
			if (r.missing) return text(NO_UNI, true);
			const results = jsonLines(r.stdout);
			if (!results.length) return text((r.stderr || r.stdout).replaceAll(ws.dir + '/', '').trim() || 'No tests found.', r.exit !== 0);
			return text(JSON.stringify(results.map(({ file, ...rest }) => rest), null, 1), r.exit !== 0);
		} finally { ws.done(); }
	},
	async format_code({ code }) {
		const ws = workspace(String(code));
		try {
			const r = await runUni(['fmt', ws.file], { cwd: ws.dir });
			if (r.missing) return text(NO_UNI, true);
			if (r.exit !== 0) return text((r.stderr || r.stdout).replaceAll(ws.dir + '/', '').trim(), true);
			return text(fs.readFileSync(ws.file, 'utf8'));
		} finally { ws.done(); }
	},
};

// ---------- the protocol ----------

const INSTRUCTIONS = `Tools for the Uni programming language. Before writing Uni, search_docs or read_doc /learn/ and /start/ pages; Uni is not Rust, Go or TypeScript. After writing code, check_code and fix every error (each has a code; explain_error explains it), then run_code or test_code. std_api gives exact standard library signatures.`;

function resourceList(pages) {
	return pages.map((p) => ({ uri: `uni-docs://${p.url}`, name: p.title, description: p.description || undefined, mimeType: 'text/markdown' }));
}

async function handle(msg) {
	const { method, params = {} } = msg;
	switch (method) {
		case 'initialize':
			return {
				protocolVersion: params.protocolVersion || '2025-06-18',
				capabilities: { tools: {}, resources: {} },
				serverInfo: { name: 'uni-docs', version: VERSION },
				instructions: INSTRUCTIONS,
			};
		case 'ping':
			return {};
		case 'tools/list':
			return { tools: TOOLS };
		case 'tools/call': {
			const fn = HANDLERS[params.name];
			if (!fn) throw Object.assign(new Error(`Unknown tool: ${params.name}`), { code: -32602 });
			try {
				return await fn(params.arguments || {});
			} catch (e) {
				return text(String(e.message || e), true);
			}
		}
		case 'resources/list': {
			const { pages } = await docs();
			return { resources: resourceList(pages) };
		}
		case 'resources/read': {
			const { pages } = await docs();
			const want = normalizePath(String(params.uri || '').replace(/^uni-docs:\/\//, ''));
			const page = pages.find((p) => normalizePath(p.url) === want);
			if (!page) throw Object.assign(new Error(`No resource ${params.uri}`), { code: -32002 });
			return { contents: [{ uri: params.uri, mimeType: 'text/markdown', text: page.markdown }] };
		}
		case 'resources/templates/list':
			return { resourceTemplates: [] };
		case 'prompts/list':
			return { prompts: [] };
		default:
			throw Object.assign(new Error(`Method not found: ${method}`), { code: -32601 });
	}
}

function send(obj) {
	process.stdout.write(JSON.stringify(obj) + '\n');
}

let buffer = '';
process.stdin.setEncoding('utf8');
process.stdin.on('data', (chunk) => {
	buffer += chunk;
	let nl;
	while ((nl = buffer.indexOf('\n')) !== -1) {
		const line = buffer.slice(0, nl).trim();
		buffer = buffer.slice(nl + 1);
		if (!line) continue;
		let msg;
		try { msg = JSON.parse(line); } catch {
			send({ jsonrpc: '2.0', id: null, error: { code: -32700, message: 'Parse error' } });
			continue;
		}
		if (msg.id === undefined || msg.id === null) continue; // a notification
		handle(msg).then(
			(result) => send({ jsonrpc: '2.0', id: msg.id, result }),
			(e) => send({ jsonrpc: '2.0', id: msg.id, error: { code: e.code || -32603, message: String(e.message || e) } }),
		);
	}
});
process.stdin.on('end', () => process.exit(0));
