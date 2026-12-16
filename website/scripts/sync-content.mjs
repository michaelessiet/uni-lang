#!/usr/bin/env node
// Builds the generated half of the site from the repository's own sources, so that nothing
// is written twice and nothing drifts:
//
//   SPEC.md                 -> reference/language/*.md   (one page per numbered section)
//   docs/guide, docs/*.md   -> guides/*.md
//   docs/std/*.md           -> std/*.md                  (the module guides)
//   compiler/std (///)      -> std/api/*.md              (from `uni doc --std --format json`)
//   examples/               -> examples/*.md             (the programs and their output)
//   `uni explain`           -> tools/errors/*.md         (every error code)
//   `uni help`              -> tools/cli.md              (every command)
//   docs/decisions, ...     -> project/*.md
//
// The handwritten pages (start/, learn/, agents/, index.mdx) live in src/content/docs and are
// not touched. Every generated folder is listed in GENERATED and in .gitignore.
//
//   node scripts/sync-content.mjs            uses ../compiler/target/release/uni, building it if missing
//   UNI=/path/to/uni node scripts/sync-content.mjs

import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { slug as githubSlug } from './slug.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const site = path.resolve(here, '..');
const repo = path.resolve(site, '..');
const docsOut = path.join(site, 'src/content/docs');
const dataOut = path.join(site, 'src/generated');
const GITHUB = 'https://github.com/michaelessiet/uni-lang';
const BLOB = `${GITHUB}/blob/main`;
const TREE = `${GITHUB}/tree/main`;

export const GENERATED = ['guides', 'reference', 'std', 'examples', 'tools', 'project'];

export function findUni() {
	if (process.env.UNI) return process.env.UNI;
	const built = path.join(repo, 'compiler/target/release/uni');
	if (!fs.existsSync(built)) {
		console.log('building the compiler (cargo build --release)...');
		execFileSync('cargo', ['build', '--release'], { cwd: path.join(repo, 'compiler'), stdio: 'inherit' });
	}
	return built;
}

// ---------- pages and links ----------

/** Every page written: repo path -> { url, anchors } so that links between docs can be rewritten. */
const pages = new Map();
/** For SPEC.md, which is split: heading slug -> page url. */
const specAnchors = new Map();
const out = []; // [file, frontmatter, body]

// Starlight drops dots from a page's path (ui.gpu.md is served at /uigpu/), so file and URL
// names use a hyphen in their place.
function seg(name) {
	return name.replace(/\./g, '-');
}

function addPage(repoPath, url, file, frontmatter, body) {
	if (repoPath) pages.set(repoPath, url);
	out.push({ repoPath, url, file, frontmatter, body });
}

function yamlString(s) {
	return JSON.stringify(String(s));
}

function frontmatterText(fm) {
	const lines = ['---'];
	for (const [k, v] of Object.entries(fm)) {
		if (v === undefined || v === null) continue;
		if (typeof v === 'object') {
			lines.push(`${k}:`);
			for (const [k2, v2] of Object.entries(v)) {
				if (typeof v2 === 'object') {
					lines.push(`  ${k2}:`);
					for (const [k3, v3] of Object.entries(v2)) lines.push(`    ${k3}: ${typeof v3 === 'string' ? yamlString(v3) : v3}`);
				} else lines.push(`  ${k2}: ${typeof v2 === 'string' ? yamlString(v2) : v2}`);
			}
		} else lines.push(`${k}: ${typeof v === 'string' ? yamlString(v) : v}`);
	}
	lines.push('---', '');
	return lines.join('\n');
}

/** Splits a Markdown file into its first `# ` heading and the rest. */
function takeTitle(text, fallback) {
	const m = text.match(/^\s*#\s+(.+?)\s*\n/);
	if (!m) return { title: fallback, body: text };
	return { title: m[1].replace(/`/g, ''), body: text.slice(m[0].length) };
}

/** The first sentence-ish paragraph, for a page's description. */
function describe(body) {
	for (const para of body.split(/\n\s*\n/)) {
		const t = para.trim();
		if (!t || /^(#|```|\||[-*] |>|<|!\[|\d+\. )/.test(t)) continue;
		const plain = t.replace(/\s+/g, ' ').replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').replace(/[`*_]/g, '');
		const first = plain.match(/^(.{20,}?[.!?])(\s|$)/);
		return (first ? first[1] : plain).slice(0, 220);
	}
	return undefined;
}

/** Turns repo-relative links into site links, and anything else in the repo into GitHub links. */
function rewriteLinks(body, fromRepoPath) {
	const fromDir = path.posix.dirname(fromRepoPath);
	const fix = (target) => {
		if (/^(https?:|mailto:|#)/.test(target)) {
			if (target.startsWith('#') && fromRepoPath === 'SPEC.md') {
				const page = specAnchors.get(target.slice(1));
				return page ? `${page}${target}` : target;
			}
			return target;
		}
		const [p, anchor] = target.split('#');
		if (!p) return target;
		const resolved = path.posix.normalize(path.posix.join(fromDir, decodeURI(p))).replace(/\/$/, '');
		if (resolved === 'SPEC.md') {
			const page = anchor ? specAnchors.get(anchor) : '/reference/language/';
			return `${page ?? '/reference/language/'}${anchor ? '#' + anchor : ''}`;
		}
		const url = pages.get(resolved) ?? pages.get(resolved + '/README.md');
		if (url) return url + (anchor ? '#' + anchor : '');
		if (resolved.startsWith('..')) return target;
		const isDir = fs.existsSync(path.join(repo, resolved)) && fs.statSync(path.join(repo, resolved)).isDirectory();
		return `${isDir ? TREE : BLOB}/${resolved}${anchor ? '#' + anchor : ''}`;
	};
	// [text](target) and [text](target "title"), outside code fences
	return mapOutsideCode(body, (chunk) =>
		chunk
			.replace(/\]\(([^)\s]+)(\s+"[^"]*")?\)/g, (m, t, title) => `](${fix(t)}${title ?? ''})`)
			.replace(/^\[([^\]]+)\]:\s*(\S+)/gm, (m, label, t) => `[${label}]: ${fix(t)}`)
	);
}

/** Applies f to the text outside ``` fences and `inline code`. */
function mapOutsideCode(text, f) {
	const parts = text.split(/(^```[\s\S]*?^```[^\n]*$)/m);
	return parts.map((p, i) => (i % 2 ? p : p.split(/(`[^`\n]+`)/).map((q, j) => (j % 2 ? q : f(q))).join(''))).join('');
}

/** Lowers every heading by `by` levels (## -> # when by = -1). */
function shiftHeadings(body, by) {
	return mapFences(body, (chunk) => chunk.replace(/^(#{1,6})(\s)/gm, (m, h, s) => '#'.repeat(Math.max(1, Math.min(6, h.length + by))) + s));
}

function mapFences(text, f) {
	const parts = text.split(/(^```[\s\S]*?^```[^\n]*$)/m);
	return parts.map((p, i) => (i % 2 ? p : f(p))).join('');
}

/** Markdown that MDX-less Starlight takes as is, with GitHub-only bits made portable. */
function clean(body) {
	// Rust-style fence tags (```uni,no_run, ```uni,ignore) become ```uni norun: highlighted, not runnable.
	body = body.replace(/^(\s*```+)uni,(?:no_run|ignore)\b/gm, '$1uni norun');
	return mapFences(body, (c) => c.replace(/<!--[\s\S]*?-->/g, ''));
}

// ---------- sources ----------

function readRepo(p) {
	return fs.readFileSync(path.join(repo, p), 'utf8');
}

function syncSpec() {
	const text = readRepo('SPEC.md');
	const lines = text.split('\n');
	const sections = [];
	let intro = [];
	let current = null;
	let inFence = false;
	for (const line of lines) {
		if (/^```/.test(line)) inFence = !inFence;
		const m = !inFence && line.match(/^##\s+(\d+)\.\s+(.+?)\s*$/);
		if (m) {
			current = { num: Number(m[1]), heading: line.slice(3).trim(), title: m[2].replace(/\s*\[(core|std)\]\s*$/, ''), tag: (m[2].match(/\[(core|std)\]/) || [])[1], lines: [] };
			sections.push(current);
			continue;
		}
		(current ? current.lines : intro).push(line);
	}
	const { title: specTitle, body: introBody } = takeTitle(intro.join('\n'), 'Uni Language Specification');
	// Anchors first, so links inside the spec can be rewritten as the pages are written.
	for (const s of sections) {
		s.slug = `${String(s.num).padStart(2, '0')}-${githubSlug(s.title)}`;
		s.url = `/reference/language/${s.slug}/`;
		specAnchors.set(githubSlug(s.heading), s.url);
		let fence = false;
		for (const l of s.lines) {
			if (/^```/.test(l)) fence = !fence;
			const h = !fence && l.match(/^#{3,6}\s+(.+?)\s*$/);
			if (h) specAnchors.set(githubSlug(h[1]), s.url);
		}
	}
	pages.set('SPEC.md', '/reference/language/');
	addPage(null, '/reference/language/', 'reference/language/index.md', {
		title: 'Language reference',
		description: 'The Uni language specification, version 0.1 draft, one page per section.',
		sidebar: { order: 0, label: 'Overview' },
	}, introBody.trim() + '\n\n## Sections\n\n' + sections.map((s) => `${s.num}. [${s.title}](${s.url})${s.tag ? ` (${s.tag})` : ''}`).join('\n') + '\n\nThe whole specification is also one file: [SPEC.md](' + BLOB + '/SPEC.md).\n');
	for (const s of sections) {
		const body = shiftHeadings(s.lines.join('\n'), -1).trim();
		const note = s.tag ? `\n\n:::note[${s.tag === 'core' ? 'Core' : 'Standard library'}]\nThis section is part of the ${s.tag === 'core' ? 'core language' : 'standard library'} (SPEC.md marks it \`[${s.tag}]\`).\n:::\n` : '';
		addPage(null, s.url, `reference/language/${s.slug}.md`, {
			title: `${s.num}. ${s.title}`,
			description: describe(body) ?? `Section ${s.num} of the Uni specification: ${s.title}.`,
			sidebar: { order: s.num, label: `${s.num}. ${s.title}` },
		}, `${note.trim() ? note.trim() + '\n\n' : ''}${body}\n`, 'SPEC.md');
	}
}

function syncFolder(repoDir, outDir, urlBase, { order = {}, skip = [], labels = {} } = {}) {
	const dir = path.join(repo, repoDir);
	if (!fs.existsSync(dir)) return;
	const files = fs.readdirSync(dir).filter((f) => f.endsWith('.md') && !skip.includes(f)).sort();
	for (const f of files) {
		const repoPath = `${repoDir}/${f}`;
		const name = f === 'README.md' ? 'index' : seg(f.replace(/\.md$/, ''));
		const url = name === 'index' ? urlBase : `${urlBase}${name}/`;
		const { title, body } = takeTitle(readRepo(repoPath), name);
		addPage(repoPath, url, `${outDir}/${name}.md`, {
			title,
			description: describe(body),
			sidebar: { order: order[f] ?? (name === 'index' ? 0 : 100), ...(labels[f] ? { label: labels[f] } : {}) },
		}, body, repoPath);
	}
}

function syncSingle(repoPath, outFile, url, order, label) {
	const { title, body } = takeTitle(readRepo(repoPath), path.basename(repoPath, '.md'));
	addPage(repoPath, url, outFile, { title, description: describe(body), sidebar: { order, ...(label ? { label } : {}) } }, body, repoPath);
}

function syncStdApi(uni) {
	const tmp = fs.mkdtempSync(path.join(process.env.TMPDIR || '/tmp', 'uni-doc-'));
	execFileSync(uni, ['doc', '--std', '--format', 'json', '-o', tmp], { stdio: 'pipe' });
	const data = JSON.parse(fs.readFileSync(path.join(tmp, 'docs.json'), 'utf8'));
	fs.mkdirSync(dataOut, { recursive: true });
	fs.writeFileSync(path.join(dataOut, 'std-api.json'), JSON.stringify(data));
	const rows = [];
	for (const m of data.modules) {
		const url = `/std/api/${seg(m.name)}/`;
		rows.push(`| [\`${m.name}\`](${url}) | ${m.summary.replace(/\|/g, '\\|')} |`);
		const lines = [];
		if (pages.has(`docs/std/${m.name}.md`)) lines.push(`:::tip\nThe guide to this module, with examples, is [${m.name}](${pages.get(`docs/std/${m.name}.md`)}). This page lists every public item, from the \`///\` comments in [compiler/std/${m.name}.uni](${BLOB}/compiler/std/${m.name}.uni).\n:::\n`);
		if (m.experimental) lines.push(':::caution[Experimental]\nThis module may change in a minor release; using it warns unless accepted ([stability](/project/stability/)).\n:::\n');
		if (m.doc) lines.push(shiftHeadings(m.doc, 1), '');
		const groups = [['Constants', ['constant']], ['Types', ['struct', 'enum', 'type']], ['Interfaces', ['interface']], ['Functions', ['function']]];
		for (const [heading, kinds] of groups) {
			const items = m.items.filter((i) => kinds.includes(i.kind));
			if (!items.length) continue;
			lines.push(`## ${heading}`, '');
			for (const it of items) {
				lines.push(`### ${it.name}`, '', '```uni', it.signature, '```', '');
				if (it.deprecated !== undefined) lines.push(`:::caution[Deprecated]\n${it.deprecated || 'Deprecated.'}\n:::\n`);
				if (it.experimental) lines.push(':::note[Experimental]\nMay change in a minor release.\n:::\n');
				if (it.doc) lines.push(shiftHeadings(it.doc, 3), '');
				for (const mem of it.members) {
					lines.push(`#### ${it.name}.${mem.name}`, '', '```uni', mem.signature, '```', '');
					if (mem.deprecated !== undefined) lines.push(`:::caution[Deprecated]\n${mem.deprecated || 'Deprecated.'}\n:::\n`);
					if (mem.doc) lines.push(shiftHeadings(mem.doc, 4), '');
				}
			}
		}
		addPage(null, url, `std/api/${seg(m.name)}.md`, {
			title: `${m.name} API`,
			description: m.summary || `Every public item of the ${m.name} module.`,
			sidebar: { label: m.name },
		}, lines.join('\n'), null);
	}
	addPage(null, '/std/api/', 'std/api/index.md', {
		title: 'API reference',
		description: 'Every public item of every standard library module, generated from the source.',
		sidebar: { order: 0, label: 'Overview' },
	}, `Generated from the \`///\` comments in [compiler/std](${TREE}/compiler/std) by \`uni doc --std --format json\`, so it always matches the compiler it was built with (uni ${data.version}).\n\nThe same data is published as [/std-api.json](/std-api.json) for tools and agents.\n\n| Module | For |\n|---|---|\n${rows.join('\n')}\n`, null);
}

function syncExamples(uni) {
	const dir = path.join(repo, 'examples');
	const entries = fs.readdirSync(dir).filter((f) => /^\d\d_/.test(f));
	const names = [...new Set(entries.map((f) => f.replace(/\.(uni|out|err|test\.out)$/, '')))].sort();
	const readme = readRepo('examples/README.md');
	const shows = new Map();
	for (const m of readme.matchAll(/^\|\s*`(\d\d_[^`/]+)\/?`\s*\|\s*(.+?)\s*\|\s*$/gm)) shows.set(m[1], m[2]);
	const rows = [];
	for (const name of names) {
		const isDir = fs.existsSync(path.join(dir, name)) && fs.statSync(path.join(dir, name)).isDirectory();
		const num = Number(name.slice(0, 2));
		const title = name.slice(3).replace(/_/g, ' ');
		const url = `/examples/${name.replace(/_/g, '-')}/`;
		const lines = [];
		const what = shows.get(name);
		if (what) lines.push(`${what}.`, '');
		const files = isDir ? listUni(path.join(dir, name)).map((f) => path.relative(dir, f)) : fs.existsSync(path.join(dir, name + '.uni')) ? [name + '.uni'] : [];
		if (!files.length) continue;
		for (const f of files) {
			const code = fs.readFileSync(path.join(dir, f), 'utf8').trimEnd();
			if (files.length > 1) lines.push(`## ${f}`, '');
			// A single-file program is runnable in the page; the playground checks it can.
			lines.push('```uni' + (files.length === 1 ? ` title="${f}"` : ` title="${f}" norun`), code, '```', '');
		}
		for (const [ext, label] of [['.out', 'Output'], ['.err', 'Standard error (the program exits with status 1)'], ['.test.out', 'Output of `uni test`']]) {
			const p = path.join(dir, name + ext);
			if (fs.existsSync(p)) lines.push(`${files.length > 1 || ext !== '.out' ? `## ${label}\n\n` : ''}\`\`\`text title="${label.replace(/`/g, '')}"`, fs.readFileSync(p, 'utf8').trimEnd(), '```', '');
		}
		lines.push(`Source: [examples/${name}${isDir ? '/' : '.uni'}](${isDir ? TREE : BLOB}/examples/${name}${isDir ? '' : '.uni'}).`);
		pages.set(`examples/${name}${isDir ? '' : '.uni'}`, url);
		addPage(null, url, `examples/${name.replace(/_/g, '-')}.md`, {
			title: `${num}. ${title[0].toUpperCase()}${title.slice(1)}`,
			description: what ? `Example program: ${what.replace(/`/g, '')}.` : `Example program ${name}.`,
			sidebar: { order: num },
		}, lines.join('\n'), null);
		rows.push(`| [${name}](${url}) | ${what ?? ''} |`);
	}
	const errorRows = [];
	const errDir = path.join(dir, 'errors');
	for (const f of fs.readdirSync(errDir).filter((f) => f.endsWith('.uni')).sort()) {
		const base = f.replace(/\.uni$/, '');
		const expected = fs.existsSync(path.join(errDir, base + '.expected')) ? fs.readFileSync(path.join(errDir, base + '.expected'), 'utf8').trimEnd() : '';
		errorRows.push(`### ${base.replace(/_/g, ' ')}\n\n\`\`\`uni title="${f}" norun\n${fs.readFileSync(path.join(errDir, f), 'utf8').trimEnd()}\n\`\`\`\n\n\`\`\`text title="uni check"\n${expected}\n\`\`\`\n`);
	}
	addPage(null, '/examples/errors/', 'examples/errors.md', {
		title: 'Compiler errors',
		description: 'Programs that do not compile, and exactly what the compiler says about each.',
		sidebar: { order: 99 },
	}, `Each program below is wrong on purpose. The compiler's message is checked by the test suite, so what you see is what \`uni check\` prints. The same errors as JSON (\`uni check --json\`) are in [examples/errors](${TREE}/examples/errors).\n\n${errorRows.join('\n')}`, null);
	addPage('examples/README.md', '/examples/', 'examples/index.md', {
		title: 'Examples',
		description: 'Example programs that tour the language, each with its exact output.',
		sidebar: { order: 0, label: 'Overview' },
	}, `These programs are the tour of the language and the compiler's acceptance tests: each one must print exactly what its page shows. Single-file programs run in the page; press **Run**.\n\n| Program | Shows |\n|---|---|\n${rows.join('\n')}\n\n[Compiler errors](/examples/errors/) shows programs that do not compile and what the compiler says.\n`, null);
}

function listUni(d) {
	const res = [];
	for (const e of fs.readdirSync(d, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
		const p = path.join(d, e.name);
		if (e.isDirectory()) res.push(...listUni(p));
		else if (/\.(uni|toml)$/.test(e.name)) res.push(p);
	}
	// main.uni first, then the rest
	return res.sort((a, b) => (path.basename(a) === 'main.uni' ? -1 : path.basename(b) === 'main.uni' ? 1 : 0));
}

function syncErrors(uni) {
	const list = execFileSync(uni, ['explain'], { encoding: 'utf8' });
	const codes = [];
	for (const line of list.split('\n')) {
		const m = line.match(/^(E\d{4})\s+(.+)$/);
		if (m) codes.push({ code: m[1], what: m[2] });
	}
	const all = [];
	for (const { code, what } of codes) {
		const text = execFileSync(uni, ['explain', code], { encoding: 'utf8' });
		const body = text.replace(/^E\d{4}:[^\n]*\n\n?/, '');
		// Indented blocks are code; Wrong/Right blocks are Uni.
		const md = indentedToFences(body);
		const url = `/tools/errors/${code.toLowerCase()}/`;
		addPage(null, url, `tools/errors/${code.toLowerCase()}.md`, {
			title: `${code}: ${what}`,
			description: `What the Uni compiler's error ${code} (${what}) means, and how to fix it.`,
			sidebar: { label: code },
		}, `${md}\n\nIn a terminal: \`uni explain ${code}\`.\n`, null);
		all.push({ code, what, url, text: body });
	}
	fs.mkdirSync(dataOut, { recursive: true });
	fs.writeFileSync(path.join(dataOut, 'errors.json'), JSON.stringify(all));
	addPage(null, '/tools/errors/', 'tools/errors/index.md', {
		title: 'Error codes',
		description: 'Every error the Uni compiler reports, by code, with an explanation and a fix.',
		sidebar: { order: 0, label: 'All error codes' },
	}, `Every diagnostic has a code. \`uni explain CODE\` prints the same page in a terminal, and \`uni check --json\` reports the code with each error ([diagnostics as JSON](/tools/diagnostics/)).\n\n| Code | Meaning |\n|---|---|\n${codes.map((c) => `| [${c.code}](/tools/errors/${c.code.toLowerCase()}/) | ${c.what.replace(/\|/g, '\\|')} |`).join('\n')}\n\nThe list is also published as [/errors.json](/errors.json).\n`, null);
}

function indentedToFences(text) {
	const lines = text.split('\n');
	const res = [];
	let i = 0;
	while (i < lines.length) {
		if (/^ {4}\S/.test(lines[i])) {
			const block = [];
			while (i < lines.length && (/^ {4}/.test(lines[i]) || (lines[i].trim() === '' && i + 1 < lines.length && /^ {4}/.test(lines[i + 1])))) {
				block.push(lines[i].slice(4));
				i++;
			}
			const looksUni = block.some((l) => /\b(fn|const|var|struct|enum|import|interface)\b/.test(l));
			const prev = res.filter((l) => l.trim()).at(-1) ?? '';
			const wrong = /^Wrong/i.test(prev);
			res.push('```' + (looksUni ? 'uni' : 'text') + (looksUni && wrong ? ' norun' : ''), ...block, '```');
		} else res.push(lines[i++]);
	}
	return res.join('\n');
}

function syncCli(uni) {
	const help = execFileSync(uni, ['help'], { encoding: 'utf8', env: { ...process.env, NO_COLOR: '1' } }).replace(/\x1b\[[0-9;]*m/g, '');
	const version = execFileSync(uni, ['--version'], { encoding: 'utf8' }).trim();
	const sections = [];
	let cur = null;
	for (const line of help.split('\n')) {
		if (/^\S/.test(line) && !/^uni |^Usage:/.test(line) && line.trim()) {
			cur = { title: line.trim(), rows: [] };
			sections.push(cur);
		} else if (cur && /^  \S/.test(line)) {
			const m = line.match(/^  (\S+(?: [^ ]+)*?)\s{2,}(.+)$/);
			if (m) cur.rows.push({ cmd: m[1], what: m[2], opts: [] });
			else cur.rows.push({ cmd: line.trim(), what: '', opts: [] });
		} else if (cur && /^\s{20,}\S/.test(line) && cur.rows.length) {
			cur.rows.at(-1).opts.push(line.trim());
		}
	}
	const body = [
		`Generated from \`uni help\` (${version}). Every command takes \`--help\`.`,
		'',
		...sections.flatMap((s) => [
			`## ${s.title}`,
			'',
			...s.rows.flatMap((r) => [`### \`uni ${r.cmd}\``, '', r.what ? `${r.what}.` : '', '', ...(r.opts.length ? ['Options: ' + r.opts.join(' ').split(/\s{2,}/).map((o) => `\`${o.trim()}\``).join(', '), ''] : [])]),
		]),
		'## More',
		'',
		'- [Tooling](/reference/language/19-tooling/) in the specification describes each command in depth.',
		'- [Building](/guides/building/) covers targets, release builds, apps and phones.',
		'- [Editor tools](/guides/editor-tools/) covers `uni lsp`, `uni fmt` and debugging.',
		'',
		'```text title="uni help"',
		help.trimEnd(),
		'```',
	].join('\n');
	addPage(null, '/tools/cli/', 'tools/cli.md', { title: 'Commands', description: 'Every uni command and its options.', sidebar: { order: 1 } }, body, null);
	addPage(null, '/tools/', 'tools/index.md', {
		title: 'Tools',
		description: 'The uni command, its error codes and its machine-readable output.',
		sidebar: { order: 0, label: 'Overview' },
	}, [
		'One executable, `uni`, holds the compiler, the standard library, the C runtime, the formatter, the test runner, the package manager and the language server.',
		'',
		'- [Commands](/tools/cli/): every command and option.',
		'- [Error codes](/tools/errors/): every diagnostic, explained.',
		'- [Diagnostics as JSON](/tools/diagnostics/): `uni check --json`, for editors, CI and agents.',
		'- [Editor tools](/guides/editor-tools/): `uni lsp`, highlighting, debugging.',
		'',
	].join('\n'), null);
	addPage(null, '/tools/diagnostics/', 'tools/diagnostics.md', {
		title: 'Diagnostics as JSON',
		description: 'The shape of `uni check --json` output, one object per line.',
		sidebar: { order: 2 },
	}, diagnosticsPage(uni), null);
}

function diagnosticsPage(uni) {
	const tmp = fs.mkdtempSync(path.join(process.env.TMPDIR || '/tmp', 'uni-diag-'));
	const file = path.join(tmp, 'bad.uni');
	fs.writeFileSync(file, 'fn half(x: f64): f64 {\n    return x / 2.0\n}\n\nfn main() {\n    const n: i64 = 3\n    print(half(n))\n}\n');
	let json = '';
	let human = '';
	try {
		execFileSync(uni, ['check', '--json', file], { encoding: 'utf8', stdio: 'pipe' });
	} catch (e) {
		json = String(e.stdout).trim();
	}
	try {
		execFileSync(uni, ['check', file], { encoding: 'utf8', stdio: 'pipe', env: { ...process.env, NO_COLOR: '1' } });
	} catch (e) {
		human = String(e.stderr || e.stdout).replace(/\x1b\[[0-9;]*m/g, '').replaceAll(tmp + '/', '').trim();
	}
	json = json.replaceAll(tmp + '/', '');
	let pretty = json;
	try {
		pretty = json.split('\n').filter(Boolean).map((l) => JSON.stringify(JSON.parse(l), null, 2)).join('\n');
	} catch {}
	return [
		'`uni check --json` prints one JSON object per diagnostic, one per line, on standard output, and exits with status 1 when there is an error. Editors, CI and agents read this rather than the colored text.',
		'',
		'For this program:',
		'',
		'```uni title="bad.uni" norun',
		fs.readFileSync(file, 'utf8').trimEnd(),
		'```',
		'',
		'`uni check bad.uni` prints:',
		'',
		'```text',
		human,
		'```',
		'',
		'and `uni check --json bad.uni` prints (shown indented here; the real output is one line per diagnostic):',
		'',
		'```json',
		pretty,
		'```',
		'',
		'## Fields',
		'',
		'| Field | Meaning |',
		'|---|---|',
		'| `code` | The error code, such as `E0101`. [Every code](/tools/errors/) has a page and `uni explain CODE`. |',
		'| `severity` | `error` or `warning`. |',
		'| `message` | One line saying what is wrong. |',
		'| `file` | The file, as it was passed. |',
		'| `span` | `line` and `col` where it starts (both from 1), and `end_col`. |',
		'| `label` | What the marked code needs, shown under it. |',
		'| `source_line` | The whole line, as written. |',
		'| `related` | Other places that explain it, each with its own `file`, `span` and `label`. |',
		'| `fixes` | Edits that fix it, which `uni fix` applies and editors offer as quick fixes. |',
		'',
		'The language server sends the same diagnostics to editors as you type; see [Editor tools](/guides/editor-tools/). The format is specified in [Diagnostics](/reference/language/18-diagnostics/).',
		'',
	].join('\n');
}

// ---------- run ----------

function main() {
	const uni = findUni();
	for (const g of GENERATED) fs.rmSync(path.join(docsOut, g), { recursive: true, force: true });

	syncSpec();
	// Guides: the guide folder and the top-level docs.
	syncFolder('docs/guide', 'guides', '/guides/', { order: { 'getting-started.md': 1, 'building.md': 2, 'native-code.md': 3, 'profiling.md': 4 } });
	syncSingle('docs/editor-tools.md', 'guides/editor-tools.md', '/guides/editor-tools/', 5);
	syncSingle('docs/live-reload.md', 'guides/live-reload.md', '/guides/live-reload/', 6);
	syncSingle('docs/performance.md', 'guides/performance.md', '/guides/performance/', 7);
	syncSingle('docs/compile-performance.md', 'guides/compile-performance.md', '/guides/compile-performance/', 8);
	syncSingle('bench/README.md', 'guides/benchmarks.md', '/guides/benchmarks/', 9, 'Benchmarks');
	syncSingle('editors/README.md', 'guides/editors.md', '/guides/editors/', 10, 'Editors and highlighters');
	addPage(null, '/guides/', 'guides/index.md', { title: 'Guides', description: 'How to build, ship, debug, profile and speed up Uni programs.', sidebar: { order: 0, label: 'Overview' } }, '', null);

	// Standard library guides, then the generated API reference.
	syncFolder('docs/std', 'std', '/std/', { order: { 'README.md': 0, 'builtins.md': 1, 'api-guidelines.md': 2, 'roadmap.md': 3 }, labels: { 'README.md': 'Overview', 'builtins.md': 'Built-in types', 'api-guidelines.md': 'API guidelines', 'roadmap.md': 'Roadmap' } });
	syncStdApi(uni);

	// Project: stability, decisions, proposals, dogfooding, contributing.
	syncSingle('docs/stability.md', 'project/stability.md', '/project/stability/', 1);
	syncFolder('docs/decisions', 'project/decisions', '/project/decisions/', { labels: { 'README.md': 'Overview' } });
	syncFolder('docs/proposals', 'project/proposals', '/project/proposals/', { labels: { 'README.md': 'Overview' } });
	syncSingle('docs/dogfooding.md', 'project/dogfooding.md', '/project/dogfooding/', 5);
	syncSingle('docs/dogfooding-ui.md', 'project/dogfooding-ui.md', '/project/dogfooding-ui/', 6);
	syncSingle('CONTRIBUTING.md', 'project/contributing.md', '/project/contributing/', 7);
	syncSingle('compiler/README.md', 'project/compiler.md', '/project/compiler/', 8, 'Inside the compiler');
	addPage('README.md', '/', null, null, null, null);
	addPage(null, '/project/', 'project/index.md', { title: 'Project', description: 'How Uni is run: stability promises, design decisions, proposals and how to help.', sidebar: { order: 0, label: 'Overview' } }, '', null);

	syncExamples(uni);
	syncErrors(uni);
	syncCli(uni);

	// Write, with links rewritten now that every page is known. Overview pages with no body get
	// a list of their section's pages.
	let n = 0;
	for (const p of out) {
		if (!p.file) continue;
		let body = p.body;
		if (body === '') {
			const prefix = p.url;
			const children = out.filter((q) => q.file && q.url !== prefix && q.url.startsWith(prefix) && q.url.slice(prefix.length).split('/').filter(Boolean).length === 1);
			body = children.map((c) => `- [${c.frontmatter.title}](${c.url})${c.frontmatter.description ? `: ${c.frontmatter.description}` : ''}`).join('\n') + '\n';
		}
		const source = p.repoPath ?? (p.url.startsWith('/reference/language/') && p.url !== '/reference/language/' ? 'SPEC.md' : null);
		if (source) body = rewriteLinks(body, source);
		body = clean(body);
		const fm = { ...p.frontmatter };
		if (source) fm.editUrl = `${GITHUB}/edit/main/${source}`;
		else fm.editUrl = false;
		const target = path.join(docsOut, p.file);
		fs.mkdirSync(path.dirname(target), { recursive: true });
		fs.writeFileSync(target, frontmatterText(fm) + body.trim() + '\n');
		n++;
	}
	fs.writeFileSync(path.join(dataOut, 'pages.json'), JSON.stringify(out.filter((p) => p.file).map((p) => ({ url: p.url, title: p.frontmatter.title, source: p.repoPath }))));
	console.log(`synced ${n} pages from the repository into src/content/docs/{${GENERATED.join(',')}}`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
