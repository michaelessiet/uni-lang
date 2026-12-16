// Every page in one file, for the MCP server and other tools: URL, title, description, section and
// Markdown. The MCP server searches and reads this instead of scraping HTML.
import type { APIRoute } from 'astro';
import { getCollection } from 'astro:content';
import { pageMarkdown, pageUrl } from '../lib/markdown';

export const GET: APIRoute = async () => {
	const docs = await getCollection('docs');
	const pages = docs
		.filter((e) => !e.id.startsWith('project/decisions/') && !e.id.startsWith('project/proposals/'))
		.map((e) => ({
			url: pageUrl(e),
			markdown_url: `/${e.id === 'index' ? 'index' : e.id}.md`,
			title: e.data.title,
			description: e.data.description ?? '',
			section: e.id.includes('/') ? e.id.split('/')[0] : '',
			markdown: pageMarkdown(e),
		}))
		.sort((a, b) => a.url.localeCompare(b.url));
	return new Response(JSON.stringify({ version: 1, pages }), {
		headers: { 'Content-Type': 'application/json; charset=utf-8' },
	});
};
