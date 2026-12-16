// The playground page: an editor, Run / Check / Format, output, problems, generated C and input.
import { submit, stop, describeProgress, encodeShare, decodeShare } from './runner.js';
import { createEditor, getText, setText } from './editor.js';

const EXAMPLES = {
	'Hello': `fn main() {
    const name = "Uni"
    print("hello from {name}")
}
`,
	'Structs and methods': `struct Rect {
    width: f64
    height: f64

    fn area(self): f64 {
        return self.width * self.height
    }

    fn scaled(self, by: f64): Rect {
        return Rect { width: self.width * by, height: self.height * by }
    }
}

fn main() {
    const r = Rect { width: 3.0, height: 2.0 }
    print("area {r.area()}")
    print(r.scaled(2.0))
}
`,
	'Enums and match': `enum Shape {
    Circle(radius: f64)
    Square(side: f64)
}

fn area(s: Shape): f64 {
    return match s {
        Circle(r) => 3.14159 * r * r
        Square(side) => side * side
    }
}

fn main() {
    const shapes = [Shape.Circle(1.0), Shape.Square(3.0)]
    for s in shapes {
        print("{area(s):.2}")
    }
}
`,
	'Errors with Result': `fn parse_port(text: str): Result<u16> {
    const n = i64.parse(text)?
    if n < 1 || n > 65535 {
        return error("port out of range: {n}")
    }
    return n as u16
}

fn main() {
    for text in ["80", "70000", "web"] {
        match parse_port(text) {
            Ok(port) => print("{text}: port {port}"),
            Err(e) => print("{text}: {e.message}"),
        }
    }
}
`,
	'Reading input': `import io

fn main(): Result<void> {
    var total = 0
    while const line = io.read_line() {
        total += i64.parse(line.trim())?
    }
    print("total {total}")
}
`,
	'Async tasks': `import time

async fn ticker(own name: String, times: i64, gap: i64) {
    for i in 0..times {
        await time.sleep(gap)
        print("{name} tick {i}")
    }
}

async fn main() {
    const fast = ticker("fast", 3, 20)
    const slow = ticker("slow", 2, 50)
    await fast
    await slow
}
`,
};
const STDIN_EXAMPLES = { 'Reading input': '10\n20\n12\n' };

const $ = (id) => document.getElementById(id);
const status = $('pg-status');
const runBtn = $('pg-run');
const views = Object.fromEntries([...document.querySelectorAll('.playground-view')].map((v) => [v.dataset.view, v]));
const tabs = [...document.querySelectorAll('.playground-tab')];
const outView = views.out;
const STORE = 'uni-playground';

function show(view) {
	for (const t of tabs) t.setAttribute('aria-selected', String(t.dataset.view === view));
	for (const [k, v] of Object.entries(views)) v.hidden = k !== view;
}
for (const t of tabs) t.addEventListener('click', () => show(t.dataset.view));

function initial() {
	const m = location.hash.match(/^#code=(.+)$/);
	if (m) { try { return decodeShare(m[1]); } catch {} }
	return localStorage.getItem(STORE) || EXAMPLES['Hello'];
}

const editor = createEditor($('pg-editor'), initial(), {
	onRun: () => run(),
	onChange: (text) => localStorage.setItem(STORE, text),
});

const select = $('pg-example');
for (const name of Object.keys(EXAMPLES)) select.append(new Option(name, name));
select.addEventListener('change', () => {
	if (!select.value) return;
	setText(editor, EXAMPLES[select.value]);
	$('pg-stdin').value = STDIN_EXAMPLES[select.value] ?? '';
	select.value = '';
});

function onEvent(ev) {
	if (ev.type === 'status') status.textContent = ev.text === 'Running' ? 'Running…' : ev.text;
	else if (ev.type === 'progress') status.textContent = describeProgress(ev);
	else if (ev.type === 'out') {
		if (ev.stream === 'stderr') {
			const s = document.createElement('span');
			s.className = 'uni-run-stderr';
			s.textContent = ev.text;
			outView.append(s);
		} else outView.append(ev.text);
	}
}

function problemsFromJson(text) {
	const list = [];
	for (const line of (text || '').split('\n')) {
		if (!line.trim().startsWith('{')) continue;
		try { list.push(JSON.parse(line)); } catch {}
	}
	return list;
}

function renderProblems(list, raw) {
	const v = views.problems;
	v.replaceChildren();
	if (!list.length) {
		const p = document.createElement('p');
		p.textContent = raw ? '' : 'No problems.';
		if (raw) { const pre = document.createElement('pre'); pre.className = 'uni-run-out'; pre.textContent = raw; v.append(pre); }
		else v.append(p);
		return;
	}
	for (const d of list) {
		const box = document.createElement('div');
		box.className = `playground-diag ${d.severity === 'warning' ? 'warning' : ''}`;
		const where = d.span?.line ? ` line ${d.span.line}` : '';
		const head = document.createElement('div');
		head.innerHTML = '';
		const code = document.createElement('a');
		code.href = `/tools/errors/${String(d.code).toLowerCase()}/`;
		code.textContent = d.code;
		head.append(code, ` ${d.message}${where ? ',' + where : ''}`);
		box.append(head);
		if (d.label) { const l = document.createElement('div'); l.textContent = d.label; box.append(l); }
		for (const fix of d.fixes || []) {
			const b = document.createElement('button');
			b.className = 'uni-run-btn';
			b.type = 'button';
			b.textContent = `Fix: ${fix.description || 'apply'}`;
			b.addEventListener('click', () => applyFix(fix));
			box.append(b);
		}
		v.append(box);
	}
}

// A fix from `uni check --json` is a list of edits: line, col and end_col (1-based, end_line
// when it spans lines) and the text to put there.
function applyFix(fix) {
	const doc = editor.state.doc;
	const at = (line, col) => doc.line(line).from + col - 1;
	const changes = (fix.edits || []).map((e) => ({
		from: at(e.line, e.col),
		to: at(e.end_line ?? e.line, e.end_col ?? e.col),
		insert: e.replace ?? '',
	}));
	if (changes.length) editor.dispatch({ changes });
	check();
}

async function check() {
	status.textContent = 'Checking…';
	const r = await submit('check', getText(editor), { onEvent });
	const list = problemsFromJson(r.json);
	renderProblems(list);
	status.textContent = list.length ? `${list.length} problem${list.length > 1 ? 's' : ''}` : 'No problems';
	show('problems');
}

let running = false;
async function run() {
	if (running) { stop(); return; }
	running = true;
	runBtn.textContent = 'Stop';
	outView.replaceChildren();
	outView.classList.remove('uni-run-failed');
	show('out');
	status.textContent = 'Compiling…';
	const r = await submit('run', getText(editor), { stdin: $('pg-stdin').value, onEvent });
	running = false;
	runBtn.textContent = 'Run';
	if (r.c) views.c.textContent = r.c;
	if (!r.ok) {
		outView.classList.add('uni-run-failed');
		outView.textContent = r.diagnostics || 'The program did not compile.';
		status.textContent = r.stage === 'c' ? 'The C compiler failed' : 'Did not compile';
		const check = await submit('check', getText(editor), {});
		renderProblems(problemsFromJson(check.json));
		return;
	}
	renderProblems(problemsFromJson(''), r.warnings || '');
	if (r.exit !== 0) {
		const s = document.createElement('span');
		s.className = 'uni-run-exit';
		s.textContent = `\nexit code ${r.exit}${r.note ? ': ' + r.note : ''}`;
		outView.append(s);
	}
	status.textContent = r.timedOut || r.stopped ? r.note : `Ran in ${Math.round(r.ms)} ms`;
}

runBtn.addEventListener('click', run);
$('pg-check').addEventListener('click', check);
$('pg-format').addEventListener('click', async () => {
	status.textContent = 'Formatting…';
	const r = await submit('format', getText(editor), { onEvent });
	if (r.exit === 0) { setText(editor, r.source); status.textContent = 'Formatted'; }
	else { renderProblems([], r.diagnostics); show('problems'); status.textContent = 'Could not format: fix the problems first'; }
});
$('pg-share').addEventListener('click', async () => {
	const url = `${location.origin}${location.pathname}#code=${encodeShare(getText(editor))}`;
	history.replaceState(null, '', url);
	try { await navigator.clipboard.writeText(url); status.textContent = 'Link copied'; }
	catch { status.textContent = 'Link is in the address bar'; }
});
