// A CodeMirror editor for Uni, loaded only when someone edits code.
import { EditorView, basicSetup } from 'codemirror';
import { indentUnit } from '@codemirror/language';
import { keymap } from '@codemirror/view';
import { indentWithTab } from '@codemirror/commands';
import { uni } from 'codemirror-lang-uni';

export function createEditor(parent, doc, { onRun, onChange } = {}) {
	const run = onRun ? [{ key: 'Mod-Enter', run: () => { onRun(); return true; } }] : [];
	return new EditorView({
		doc,
		parent,
		extensions: [
			basicSetup,
			indentUnit.of('    '),
			uni(),
			keymap.of([...run, indentWithTab]),
			EditorView.updateListener.of((u) => { if (u.docChanged) onChange?.(u.state.doc.toString()); }),
			EditorView.theme({
				'&': { fontSize: 'var(--sl-text-code, 0.875rem)' },
				'.cm-content, .cm-gutter': { minHeight: '6rem' },
				'.cm-scroller': { fontFamily: 'var(--__sl-font-mono)' },
			}),
		],
	});
}

export function getText(view) {
	return view.state.doc.toString();
}

export function setText(view, text) {
	view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
}
