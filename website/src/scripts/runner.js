// The page's side of the in-browser runner: one shared worker, a queue of jobs, and a time limit.
// A program that runs past the limit is stopped by terminating the worker; the next job starts a new one.
const TIME_LIMIT_MS = 15000;

let worker = null;
let nextId = 1;
let current = null;
const queue = [];

function startWorker() {
	worker = new Worker(new URL('./uni-worker.js', import.meta.url), { type: 'module' });
	worker.onmessage = ({ data }) => {
		if (!current) return;
		if (data.type === 'done') {
			const job = current;
			clearTimeout(job.timer);
			current = null;
			job.resolve(data);
			pump();
		} else {
			current.onEvent?.(data);
		}
	};
	worker.onerror = (e) => {
		if (!current) return;
		const job = current;
		clearTimeout(job.timer);
		current = null;
		worker.terminate();
		worker = null;
		job.resolve({ type: 'done', ok: false, stage: 'internal', diagnostics: e.message || 'The runner stopped unexpectedly.' });
		pump();
	};
}

function pump() {
	if (current || queue.length === 0) return;
	current = queue.shift();
	if (!worker) startWorker();
	const job = current;
	let running = false;
	const arm = () => {
		clearTimeout(job.timer);
		job.timer = setTimeout(() => {
			if (current !== job) return;
			worker.terminate();
			worker = null;
			current = null;
			job.resolve({ type: 'done', ok: true, exit: 124, timedOut: true, note: `Stopped after ${TIME_LIMIT_MS / 1000} seconds.` });
			pump();
		}, TIME_LIMIT_MS);
	};
	// The clock starts when the program starts, so the first download does not count against it.
	const onEvent = job.onEvent;
	job.onEvent = (ev) => {
		if (ev.type === 'status' && ev.text === 'Running' && !running) { running = true; arm(); }
		onEvent?.(ev);
	};
	worker.postMessage({ id: job.id, action: job.action, source: job.source, stdin: job.stdin });
}

/** Run, check, format or translate `source`. `onEvent` gets status, download progress and output as it comes. */
export function submit(action, source, { stdin = '', onEvent } = {}) {
	return new Promise((resolve) => {
		queue.push({ id: nextId++, action, source, stdin, onEvent, resolve });
		pump();
	});
}

/** Stops whatever is running now. */
export function stop() {
	if (!current || !worker) return;
	const job = current;
	clearTimeout(job.timer);
	worker.terminate();
	worker = null;
	current = null;
	job.resolve({ type: 'done', ok: true, exit: 130, stopped: true, note: 'Stopped.' });
	pump();
}

export function describeProgress(ev) {
	if (!ev.total) return 'Downloading the C compiler (first run only)';
	const pct = Math.round((ev.done / ev.total) * 100);
	const mb = (n) => (n / 1048576).toFixed(0);
	return `Downloading the C compiler, first run only: ${pct}% of ${mb(ev.total)} MB`;
}

export function encodeShare(source) {
	const bytes = new TextEncoder().encode(source);
	let bin = '';
	for (const b of bytes) bin += String.fromCharCode(b);
	return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export function decodeShare(text) {
	const b64 = text.replace(/-/g, '+').replace(/_/g, '/');
	const bin = atob(b64);
	return new TextDecoder().decode(Uint8Array.from(bin, (c) => c.charCodeAt(0)));
}
