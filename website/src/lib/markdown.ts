// Clean Markdown for each page, for AI agents and for "View as Markdown": the page's own source
// with its title and description on top, MDX imports and components taken out, and the output
// recorded for each runnable example written under it.
import type { CollectionEntry } from 'astro:content';
import { codeHash, isRunnable } from '../plugins/runnable.mjs';
import outputsJson from '../generated/outputs.json';

const outputs = outputsJson as Record<string, { stdout: string; stderr: string; exit: number; browser?: boolean }>;

export function pageUrl(entry: CollectionEntry<'docs'>): string {
	const id = entry.id === 'index' ? '' : entry.id;
	return id ? `/${id}/` : '/';
}

export function markdownPath(entry: CollectionEntry<'docs'>): string {
	return entry.id === 'index' || entry.id === '' ? 'index' : entry.id;
}

const FENCE = /^([ \t]*)(`{3,}|~{3,})([\w-]*)([^\n]*)\n([\s\S]*?)\n\1\2[ \t]*$/gm;

function withOutputs(body: string): string {
	return body.replace(FENCE, (block, indent, fence, lang, meta, code, offset, whole) => {
		if (!isRunnable(lang, code, meta)) return block;
		const rec = outputs[codeHash(code)];
		// As on the HTML page: a program that failed at build time and cannot run in the browser
		// needs something the build did not have (a server, a database, other files), so no output.
		if (!rec || (rec.exit !== 0 && !rec.browser)) return block;
		// Leave it alone when the page already shows the output right after the block.
		const after = whole.slice(offset + block.length).replace(/^\s*\n/, '');
		if (/^```(text|txt|console)?\s*\n/.test(after)) return block;
		const out = (rec.stdout + rec.stderr).replace(/\s+$/, '');
		const label = rec.exit === 0 ? 'Output:' : `Output (exit code ${rec.exit}):`;
		return `${block}\n\n${label}\n\n\`\`\`text\n${out || '(no output)'}\n\`\`\``;
	});
}

function stripMdx(body: string): string {
	return body
		.replace(/^import\s.+?from\s+['"].+?['"];?\s*$/gm, '')
		.replace(/^\s*<\/?(CardGrid|Card|LinkCard|Tabs|TabItem|Steps|Aside)\b[^>]*>\s*$/gm, (tag) => {
			const m = tag.match(/<LinkCard[^>]*title="([^"]+)"[^>]*description="([^"]+)"[^>]*href="([^"]+)"/);
			if (m) return `- [${m[1]}](${m[3]}): ${m[2]}`;
			const c = tag.match(/<Card[^>]*title="([^"]+)"/);
			return c ? `\n**${c[1]}.** ` : '';
		})
		.replace(/\n{3,}/g, '\n\n');
}

export function pageMarkdown(entry: CollectionEntry<'docs'>): string {
	const { title, description } = entry.data;
	let body = entry.body ?? '';
	if (entry.filePath?.endsWith('.mdx')) body = stripMdx(body);
	const head = `# ${title}\n\n${description ? `> ${description}\n\n` : ''}`;
	return head + withOutputs(body).trim() + '\n';
}
