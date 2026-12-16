// Every page as plain Markdown: /start/install.md, /std/json.md, and /index.md for the home page.
import type { APIRoute, GetStaticPaths } from 'astro';
import { getCollection, type CollectionEntry } from 'astro:content';
import { markdownPath, pageMarkdown } from '../lib/markdown';

export const getStaticPaths: GetStaticPaths = async () => {
	const docs = await getCollection('docs');
	return docs.map((entry) => ({ params: { slug: markdownPath(entry) }, props: { entry } }));
};

export const GET: APIRoute = ({ props }) =>
	new Response(pageMarkdown((props as { entry: CollectionEntry<'docs'> }).entry), {
		headers: { 'Content-Type': 'text/markdown; charset=utf-8' },
	});
