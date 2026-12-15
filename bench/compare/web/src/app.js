// The benchmark's app in a web view (Electron and Tauri), one mode at a time (SPEC.md):
// list, chat, balls, grid, doc. `window.bench` is the native side (electron/app/preload.js,
// or bench.js for Tauri): config, print, firstFrame, readDoc.
'use strict';
const cfg = window.bench.config;
const mode = cfg.mode || 'list';
const W = 400, H = 700;

// The frame after next has been handed to the compositor: the change is on screen.
const presented = (cb) => requestAnimationFrame(() => requestAnimationFrame(cb));
const timed = (name, t0) => presented(() => window.bench.print(`BENCH ${name}=${(performance.now() - t0).toFixed(1)}`));
const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};
const keys = {};
window.addEventListener('keydown', (e) => { if (keys[e.key]) keys[e.key](performance.now()); });
const firstFrame = () => window.addEventListener('load', () => presented(() => window.bench.firstFrame()));

// ---- list: 10,000 rows, virtualized by hand (only the rows in view exist, reused).
function list() {
  const ROW = 52, OVERSCAN = 4;
  const items = [];
  for (let i = 0; i < 10000; i++) items.push('Row ' + i);
  const header = el('header', 'top', cfg.open ? 'List' : '10,000 rows');
  document.body.append(header);
  const pool = [];
  let viewport, spacer;
  function rowAt(k) {
    if (!pool[k]) {
      const e = el('div', 'row');
      e.innerHTML = '<div class="title"></div><div class="sub"></div>';
      spacer.appendChild(e);
      pool[k] = { e, title: e.firstChild, sub: e.lastChild, index: -1, text: null };
    }
    return pool[k];
  }
  function render(force) {
    const first = Math.max(0, Math.floor(viewport.scrollTop / ROW) - OVERSCAN);
    const last = Math.min(items.length, Math.ceil((viewport.scrollTop + viewport.clientHeight) / ROW) + OVERSCAN);
    let k = 0;
    for (let i = first; i < last; i++, k++) {
      const r = rowAt(k);
      if (r.index !== i || r.text !== items[i] || force) {
        r.index = i;
        r.text = items[i];
        r.e.style.top = i * ROW + 'px';
        r.title.textContent = items[i];
        r.sub.textContent = 'Item number ' + i + ' of ' + items.length;
      }
      r.e.hidden = false;
    }
    for (; k < pool.length; k++) pool[k].e.hidden = true;
  }
  function show() {
    viewport = el('div');
    viewport.id = 'viewport';
    spacer = el('div');
    spacer.id = 'spacer';
    spacer.style.height = items.length * ROW + 'px';
    viewport.append(spacer);
    document.body.append(viewport);
    header.textContent = items.length.toLocaleString('en-US') + ' rows';
    viewport.addEventListener('scroll', () => render(false), { passive: true });
    window.addEventListener('resize', () => render(false));
    render(false);
  }
  if (!cfg.open) show();
  keys.o = (t0) => { if (!viewport) { show(); timed('list_open_ms', t0); } };
  keys.i = (t0) => {
    const fresh = [];
    for (let k = 0; k < 1000; k++) fresh.push('New row ' + k);
    items.unshift(...fresh);
    spacer.style.height = items.length * ROW + 'px';
    header.textContent = items.length.toLocaleString('en-US') + ' rows';
    render(true);
    timed('insert_ms', t0);
  };
  keys.t = (t0) => { document.body.classList.toggle('alt'); timed('restyle_ms', t0); };
  firstFrame();
}

// ---- chat: WhatsApp-style, 10,000 messages (SPEC.md: the same generator in every app).
const WORDS = ('lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore et ' +
  'dolore magna aliqua enim ad minim veniam quis nostrud exercitation ullamco laboris nisi aliquip ex ea commodo ' +
  'consequat duis aute irure in reprehenderit voluptate velit esse cillum fugiat nulla pariatur').split(' ');
function message(i) {
  const h = Math.imul(i, 2654435761) >>> 0;
  let n = 1 + (h % 12);
  if (h % 5 === 0) n += 12 + ((h >>> 8) % 20);
  const start = (h >>> 4) % WORDS.length;
  const words = [];
  for (let k = 0; k < n; k++) words.push(WORDS[(start + k) % WORDS.length]);
  const text = words.join(' ');
  const hh = (9 + Math.floor(i / 60)) % 24, mm = i % 60;
  return { text: text[0].toUpperCase() + text.slice(1), sent: ((h >>> 12) & 1) === 0,
           time: String(hh).padStart(2, '0') + ':' + String(mm).padStart(2, '0') };
}
function chat() {
  const bar = el('div', 'bar');
  bar.innerHTML = '<div class="avatar">AL</div><div><div class="name">Alice Lee</div><div class="status">online</div></div>';
  const msgs = el('div');
  msgs.id = 'msgs';
  const spacer = el('div');
  spacer.className = 'spacer';
  msgs.append(spacer);
  const input = el('div', 'input');
  input.innerHTML = '<div class="field">Message</div><div class="send"></div>';
  document.body.append(bar, msgs, input);

  // A list of rows of their own heights, virtualized by hand as the list mode is: only the
  // rows in view are in the DOM, each measured when it is first shown (estimated until then);
  // the row at the top stays put when rows above it turn out taller or shorter.
  const EST = 60, PAD = 6;
  let count = 10000, stick = true;
  let heights = new Float64Array(16384), tops = new Float64Array(16385), dirty = true;
  const shown = new Map();
  const height = (i) => heights[i] || EST;
  const layout = () => {
    if (!dirty) return;
    let t = PAD;
    for (let i = 0; i < count; i++) { tops[i] = t; t += height(i); }
    tops[count] = t;
    spacer.style.height = t + PAD + 'px';
    dirty = false;
  };
  const rowAt = (y) => {  // the last row whose top is at or above y
    let lo = 0, hi = count - 1;
    while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (tops[mid] <= y) lo = mid; else hi = mid - 1; }
    return lo;
  };
  const bubble = (i) => {
    const m = message(i);
    const row = el('div', m.sent ? 'msg out' : 'msg');
    const b = el('div', 'b');
    const meta = el('span', 'meta', m.time + ' ');
    if (m.sent) meta.append(el('span', 'ticks', '✓✓'));
    b.append(document.createTextNode(m.text), meta);
    row.append(b);
    return row;
  };
  function render() {
    for (let pass = 0; pass < 4; pass++) {
      layout();
      if (stick) msgs.scrollTop = tops[count] + PAD - msgs.clientHeight;
      const top = msgs.scrollTop, view = msgs.clientHeight;
      const first = rowAt(top), anchorOffset = top - tops[first];
      let last = first;
      while (last < count && tops[last] < top + view) last++;
      for (const [i, e] of shown) if (i < first || i >= last) { e.remove(); shown.delete(i); }
      const fresh = [];
      for (let i = first; i < last; i++) {
        let e = shown.get(i);
        if (!e) { e = bubble(i); spacer.append(e); shown.set(i, e); fresh.push(i); }
        e.style.top = tops[i] + 'px';
      }
      let changed = false;
      for (const i of fresh) {
        const hgt = shown.get(i).offsetHeight;
        if (hgt !== heights[i]) { heights[i] = hgt; changed = dirty = true; }
      }
      if (!changed) return;
      layout();
      for (const [i, e] of shown) e.style.top = tops[i] + 'px';
      if (!stick) msgs.scrollTop = tops[first] + anchorOffset;
    }
  }
  msgs.addEventListener('scroll', () => render(), { passive: true });
  render();

  // (a) Up from the bottom to the top at 24,000 px/s, a step each frame.
  keys.s = () => {
    stick = false;
    const from = msgs.scrollTop;
    let t0 = null;
    const step = (t) => {
      if (t0 === null) t0 = t;
      msgs.scrollTop = from - 24000 * (t - t0) / 1000;
      render();
      if (msgs.scrollTop > 0) requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  };
  // (b) A message every 16 ms for 5 s, the list kept at its bottom.
  keys.c = () => {
    stick = true;
    const t0 = performance.now();
    const timer = setInterval(() => {
      if (count + 1 >= heights.length) {
        const h2 = new Float64Array(heights.length * 2); h2.set(heights); heights = h2;
        tops = new Float64Array(heights.length + 1);
      }
      count++;
      dirty = true;
      render();
      if (performance.now() - t0 >= 5000) clearInterval(timer);
    }, 16);
  };
  firstFrame();
}

// ---- balls: N circles of 8-24 px bouncing, drawn on one 2D canvas each frame.
function lcg(seed) {
  let s = seed;
  return () => { s = (Math.imul(s, 1103515245) + 12345) & 0x7fffffff; return s / 2147483648; };
}
function balls() {
  const n = parseInt(cfg.balls || '1000', 10);
  const rnd = lcg(12345);
  const b = [];
  for (let k = 0; k < n; k++) {
    const x = rnd() * W, y = rnd() * H, r = 4 + rnd() * 8;
    const vx = (50 + rnd() * 200) * (rnd() < 0.5 ? -1 : 1), vy = (50 + rnd() * 200) * (rnd() < 0.5 ? -1 : 1);
    const c = `rgb(${30 + Math.floor(rnd() * 200)},${30 + Math.floor(rnd() * 200)},${30 + Math.floor(rnd() * 200)})`;
    b.push({ x, y, r, vx, vy, c });
  }
  const canvas = el('canvas');
  canvas.width = W;
  canvas.height = H;
  document.body.append(canvas);
  const ctx = canvas.getContext('2d');
  let last = null;
  const frame = (t) => {
    const dt = last === null ? 0 : Math.min(0.05, (t - last) / 1000);
    last = t;
    ctx.fillStyle = '#fff';
    ctx.fillRect(0, 0, W, H);
    for (const o of b) {
      o.x += o.vx * dt;
      o.y += o.vy * dt;
      if (o.x < o.r) { o.x = o.r; o.vx = Math.abs(o.vx); }
      if (o.x > W - o.r) { o.x = W - o.r; o.vx = -Math.abs(o.vx); }
      if (o.y < o.r) { o.y = o.r; o.vy = Math.abs(o.vy); }
      if (o.y > H - o.r) { o.y = H - o.r; o.vy = -Math.abs(o.vy); }
      ctx.fillStyle = o.c;
      ctx.beginPath();
      ctx.arc(o.x, o.y, o.r, 0, 2 * Math.PI);
      ctx.fill();
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  firstFrame();
}

// ---- grid: 1,000 cells (a coloured square and a label) in a CSS grid, all in the DOM.
const PALETTE = ['#e53935', '#8e24aa', '#3949ab', '#039be5', '#00897b', '#7cb342', '#fdd835', '#fb8c00'];
function grid() {
  const header = el('header', 'top', 'Grid');
  document.body.append(header);
  const ids = [];
  for (let k = 0; k < 1000; k++) ids.push(k);
  let shift = 0, made = 1000, box = null;
  const cell = (id) => {
    const c = el('div', 'cell');
    const sq = el('div', 'sq');
    sq.style.background = PALETTE[(id + shift) % 8];
    c.append(sq, el('div', 'lbl', id < 1000 ? String(id) : 'N' + (id - 1000)));
    c.sq = sq;
    c.id_ = id;
    return c;
  };
  keys.o = (t0) => {
    if (box) return;
    box = el('div');
    box.id = 'grid';
    for (const id of ids) box.append(cell(id));
    document.body.append(box);
    header.textContent = 'Grid: ' + box.children.length + ' cells';
    timed('grid_open_ms', t0);
  };
  keys.t = (t0) => {
    shift++;
    for (const c of box.children) c.sq.style.background = PALETTE[(c.id_ + shift) % 8];
    timed('grid_restyle_ms', t0);
  };
  keys.i = (t0) => {
    const frag = document.createDocumentFragment();
    for (let k = 0; k < 100; k++) frag.append(cell(made++));
    box.prepend(frag);
    header.textContent = 'Grid: ' + box.children.length + ' cells';
    timed('grid_insert_ms', t0);
  };
  firstFrame();
}

// ---- doc: a 2.4 MB source file in CodeMirror 6 (loaded only in this mode).
function doc() {
  const header = el('header', 'top', 'Document');
  document.body.append(header);
  const s = el('script');
  s.src = 'dist/cm.js';
  document.head.append(s);
  keys.o = async (t0) => {
    if (keys.o.done) return;
    keys.o.done = true;
    const text = await window.bench.readDoc();
    const host = el('div');
    host.id = 'doc';
    document.body.append(host);
    new CM.EditorView({ doc: text, extensions: [CM.basicSetup], parent: host });
    header.textContent = 'Document: ' + (text.length / 1e6).toFixed(1) + ' MB';
    timed('doc_open_ms', t0);
  };
  firstFrame();
}

({ list, chat, balls, grid, doc })[mode]();
