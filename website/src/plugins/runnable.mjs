// Marks runnable Uni code blocks so the page script can add Run, Edit and an output panel.
//
// A ```uni block is runnable when it has `fn main(` and its meta has no `norun`. The output
// recorded by scripts/record-outputs.mjs (src/generated/outputs.json) is attached, so readers
// see the result before they run anything.
import { createHash } from 'node:crypto';
import { readFileSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const outputsFile = fileURLToPath(new URL('../generated/outputs.json', import.meta.url));

export function codeHash(code) {
	return createHash('sha256').update(code.trim()).digest('hex').slice(0, 16);
}

export function isRunnable(lang, code, meta = '') {
	return lang === 'uni' && /\bfn\s+main\s*\(/.test(code) && !/(^|\s)norun(\s|$)/.test(meta);
}

let outputs;
function recorded() {
	if (!outputs) outputs = existsSync(outputsFile) ? JSON.parse(readFileSync(outputsFile, 'utf8')) : {};
	return outputs;
}

export function pluginRunnable() {
	return {
		name: 'uni-runnable',
		hooks: {
			postprocessRenderedBlock: ({ codeBlock, renderData }) => {
				if (!isRunnable(codeBlock.language, codeBlock.code, codeBlock.meta)) return;
				const hash = codeHash(codeBlock.code);
				const rec = recorded()[hash];
				// A program that failed when the site was built, and cannot run in the browser either,
				// needs something a reader's page does not have (a database, a server, arguments).
				if (rec && rec.exit !== 0 && !rec.browser) return;
				const props = renderData.blockAst.properties;
				props.dataUniRunnable = '';
				props.dataUniHash = hash;
				props.dataUniCode = codeBlock.code;
				if (rec) {
					const output = rec.stdout + (rec.stderr ? rec.stderr : '');
					props.dataUniOutput = output;
					props.dataUniExit = String(rec.exit);
					props.dataUniBrowser = rec.browser ? 'yes' : 'no';
					// The output, in the page itself for readers without scripts; the script replaces it.
					const h = (tagName, className, children) => ({ type: 'element', tagName, properties: { className: [className] }, children });
					const text = (value) => ({ type: 'text', value });
					renderData.blockAst.children.push(
						h('div', 'uni-run-static', [
							h('div', 'uni-run-label', [text(rec.exit === 0 ? 'Output' : `Output (exit code ${rec.exit})`)]),
							h('pre', 'uni-run-out', [text(output || '(no output)')]),
						]),
					);
				}
			},
		},
	};
}
