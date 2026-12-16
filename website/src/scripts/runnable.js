// Turns each runnable Uni code block into a small playground: Run, Edit, Reset, Open in playground,
// and an output panel that starts with the output recorded when the site was built.
import { submit, stop, describeProgress, encodeShare } from './runner.js';

const NOT_IN_BROWSER =
	'This program needs something the in-browser runner does not have (other processes, the network, files on disk or command-line arguments). The output shown was recorded from a real run.';

function el(tag, attrs = {}, ...children) {
	const e = document.createElement(tag);
	for (const [k, v] of Object.entries(attrs)) {
		if (k === 'class') e.className = v;
		else if (k === 'text') e.textContent = v;
		else e.setAttribute(k, v);
	}
	for (const c of children) if (c) e.append(c);
	return e;
}

function codeOf(block) {
	const pre = block.querySelector('pre');
	return pre ? pre.innerText.replace(/\n$/, '') : '';
}

function isPlainText(block) {
	const pre = block?.querySelector?.('pre');
	const lang = pre?.getAttribute('data-language');
	return !!pre && (lang === 'text' || lang === 'plaintext' || lang === 'txt' || lang === 'console');
}

const norm = (s) => s.replace(/\s+$/g, '').replace(/^\s*\n/, '');

function setup(figure) {
	const wrapper = figure.closest('.expressive-code') || figure;
	if (wrapper.dataset.uniReady) return;
	wrapper.dataset.uniReady = '1';
	figure.querySelector('.uni-run-static')?.remove();

	const original = figure.dataset.uniCode ?? codeOf(figure);
	const recordedOutput = figure.dataset.uniOutput;
	const recordedExit = figure.dataset.uniExit;
	const inBrowser = figure.dataset.uniBrowser !== 'no';

	// A plain block right after the code that only repeats the output is shown by the panel instead.
	const next = wrapper.nextElementSibling;
	if (recordedOutput != null && next && next.classList.contains('expressive-code') && isPlainText(next)) {
		if (norm(codeOf(next)) === norm(recordedOutput)) next.hidden = true;
	}

	let editor = null;
	let editorMod = null;
	const editorHost = el('div', { class: 'uni-run-editor', hidden: '' });

	const runBtn = el('button', { class: 'uni-run-btn uni-run-primary', type: 'button', text: 'Run' });
	const editBtn = el('button', { class: 'uni-run-btn', type: 'button', text: 'Edit' });
	const resetBtn = el('button', { class: 'uni-run-btn', type: 'button', text: 'Reset', hidden: '' });
	const openLink = el('a', { class: 'uni-run-btn', href: '/playground/', text: 'Open in playground' });
	const status = el('span', { class: 'uni-run-status', role: 'status', 'aria-live': 'polite' });
	const bar = el('div', { class: 'uni-run-bar' }, runBtn, editBtn, resetBtn, openLink, status);

	const outLabel = el('div', { class: 'uni-run-label', text: 'Output' });
	const outPre = el('pre', { class: 'uni-run-out', tabindex: '0' });
	const note = el('p', { class: 'uni-run-note', hidden: '' });
	const panel = el('div', { class: 'uni-run-panel' }, outLabel, outPre, note);
	const box = el('div', { class: 'uni-run' }, editorHost, bar, panel);
	wrapper.after(box);

	function showRecorded() {
		if (recordedOutput == null) { panel.hidden = true; return; }
		panel.hidden = false;
		outLabel.textContent = 'Output';
		outPre.textContent = recordedOutput || '(no output)';
		outPre.classList.toggle('uni-run-failed', recordedExit && recordedExit !== '0');
		if (recordedExit && recordedExit !== '0') addExit(Number(recordedExit));
		note.hidden = inBrowser;
		note.textContent = inBrowser ? '' : NOT_IN_BROWSER;
	}

	function addExit(code) {
		const s = el('span', { class: 'uni-run-exit', text: `\nexit code ${code}` });
		outPre.append(s);
	}

	const current = () => (editor ? editorMod.getText(editor) : original);

	function updateLink() {
		openLink.href = `/playground/#code=${encodeShare(current())}`;
	}
	updateLink();
	openLink.addEventListener('focus', updateLink);
	openLink.addEventListener('pointerenter', updateLink);

	let running = false;
	async function run() {
		if (running) { stop(); return; }
		running = true;
		runBtn.textContent = 'Stop';
		panel.hidden = false;
		note.hidden = true;
		outLabel.textContent = 'Output';
		outPre.textContent = '';
		outPre.classList.remove('uni-run-failed');
		let gotOutput = false;
		const res = await submit('run', current(), {
			onEvent(ev) {
				if (ev.type === 'status') status.textContent = ev.text === 'Running' ? 'Running' : `${ev.text}…`;
				else if (ev.type === 'progress') status.textContent = describeProgress(ev);
				else if (ev.type === 'out') {
					gotOutput = true;
					const span = document.createTextNode(ev.text);
					if (ev.stream === 'stderr') outPre.append(el('span', { class: 'uni-run-stderr' }, span));
					else outPre.append(span);
				}
			},
		});
		running = false;
		runBtn.textContent = 'Run';
		if (!res.ok) {
			outLabel.textContent = res.stage === 'uni' ? 'Compile errors' : 'Could not run';
			outPre.textContent = res.diagnostics || 'Something went wrong.';
			outPre.classList.add('uni-run-failed');
			status.textContent = '';
			if (res.stage === 'c' && !inBrowser) { note.hidden = false; note.textContent = NOT_IN_BROWSER; }
			return;
		}
		if (!gotOutput && !res.note) outPre.textContent = '(no output)';
		if (res.exit !== 0) { outPre.classList.add('uni-run-failed'); addExit(res.exit); }
		if (res.note) { note.hidden = false; note.textContent = res.note; }
		status.textContent = res.ms != null ? `Ran in ${Math.max(1, Math.round(res.ms))} ms` : '';
	}

	async function edit() {
		if (editor) { editor.focus(); return; }
		editBtn.disabled = true;
		editorMod = await import('./editor.js');
		editorHost.hidden = false;
		wrapper.hidden = true;
		editor = editorMod.createEditor(editorHost, original, { onRun: run, onChange: () => { resetBtn.hidden = false; } });
		editor.focus();
		editBtn.hidden = true;
		resetBtn.hidden = false;
	}

	function reset() {
		if (editor) { editor.destroy(); editor = null; }
		editorHost.hidden = true;
		wrapper.hidden = false;
		editBtn.hidden = false;
		editBtn.disabled = false;
		resetBtn.hidden = true;
		status.textContent = '';
		showRecorded();
	}

	runBtn.addEventListener('click', run);
	editBtn.addEventListener('click', edit);
	resetBtn.addEventListener('click', reset);
	showRecorded();
}

function init() {
	document.querySelectorAll('figure[data-uni-runnable]').forEach(setup);
}

if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init);
else init();
document.addEventListener('astro:page-load', init);
