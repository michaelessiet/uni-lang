// The Uni documentation site. See README.md for how the pieces fit together.
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import starlightLlmsTxt from 'starlight-llms-txt';

// Where the site will live once it is deployed. Links in llms.txt and the sitemap use it.
const site = process.env.SITE_URL || 'http://localhost:4321';

export default defineConfig({
	site,
	// codemirror-lang-uni is linked from ../editors/codemirror; resolve its imports from this folder.
	vite: { resolve: { dedupe: ['@codemirror/language', '@codemirror/state', '@codemirror/view', '@codemirror/autocomplete', '@lezer/common', '@lezer/highlight', '@lezer/lr'] } },
	integrations: [
		starlight({
			title: 'Uni',
			description:
				'Uni is a small systems language that compiles to C: value types, ownership without a borrow checker, and a batteries-included standard library.',
			logo: { src: './src/assets/logo.svg', replacesTitle: false },
			favicon: '/favicon.svg',
			social: [{ icon: 'github', label: 'GitHub', href: 'https://github.com/michaelessiet/uni-lang' }],
			editLink: { baseUrl: 'https://github.com/michaelessiet/uni-lang/edit/main/website/' },
			customCss: ['./src/styles/custom.css'],
			lastUpdated: false,
			components: {
				PageTitle: './src/components/PageTitle.astro',
				MarkdownContent: './src/components/MarkdownContent.astro',
			},
			head: [
				{ tag: 'link', attrs: { rel: 'alternate', type: 'text/plain', href: '/llms.txt', title: 'llms.txt' } },
			],
			sidebar: [
				{
					label: 'Start here',
					items: [
						{ label: 'What is Uni?', slug: 'start/introduction' },
						{ label: 'Install', slug: 'start/install' },
						{ label: 'Your first program', slug: 'start/first-program' },
						{ label: 'A tour of Uni', slug: 'guides/getting-started' },
						{ label: 'Playground', link: '/playground/' },
					],
				},
				{ label: 'Learn Uni', items: [{ autogenerate: { directory: 'learn' } }] },
				{ label: 'Guides', collapsed: true, items: [{ autogenerate: { directory: 'guides' } }] },
				{ label: 'Language reference', collapsed: true, items: [{ autogenerate: { directory: 'reference' } }] },
				{ label: 'Standard library', collapsed: true, items: [{ autogenerate: { directory: 'std' } }] },
				{ label: 'Tools', collapsed: true, items: [{ autogenerate: { directory: 'tools' } }] },
				{ label: 'Examples', collapsed: true, items: [{ autogenerate: { directory: 'examples' } }] },
				{ label: 'For agents', collapsed: true, items: [{ autogenerate: { directory: 'agents' } }] },
				{ label: 'Project', collapsed: true, items: [{ autogenerate: { directory: 'project' } }] },
			],
			plugins: [
				starlightLlmsTxt({
					projectName: 'Uni',
					description:
						'Uni is a small systems programming language that compiles to C. Files end in `.uni`; the `uni` command builds, runs, tests, formats and checks them.',
					details: [
						'- Uni is not Rust, Go or Swift, even where the syntax looks alike. Check the language reference before assuming a feature exists.',
						'- Every program starts at `fn main()`. `print` writes a line.',
						'- Use `uni check --json FILE` to get machine-readable diagnostics and `uni explain CODE` for an error code.',
						'- Each page is also served as Markdown: add `.md` to its URL, for example `/learn/variables.md`.',
					].join('\n'),
					customSets: [
						{ label: 'Learn Uni', description: 'step-by-step lessons for people new to the language', paths: ['learn/**', 'start/**'] },
						{ label: 'Language reference', description: 'the full language specification', paths: ['reference/**'] },
						{ label: 'Standard library', description: 'every std module, with its API', paths: ['std/**'] },
						{ label: 'Tools and errors', description: 'the uni command, diagnostics and every error code', paths: ['tools/**'] },
					],
					optionalLinks: [
						{ label: 'Standard library API (JSON)', url: `${site}/std-api.json`, description: 'every public std item with its signature and doc comment' },
						{ label: 'Error codes (JSON)', url: `${site}/errors.json`, description: 'every compiler error code with its explanation' },
					],
					exclude: ['project/decisions/**', 'project/proposals/**'],
				}),
			],
		}),
	],
});
