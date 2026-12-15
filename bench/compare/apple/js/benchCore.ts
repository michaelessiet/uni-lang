// What the JavaScript apps share (One, NitroUI; React Native's App.tsx has its own copy): the
// seeded data of every mode, as ../native/Sources/Bench/BenchData.swift makes it, and each
// mode's script with the probe's timings (../probe/bench_probe.h, bench_ready). The setup
// scripts copy this file into each app (../one/setup.sh, ../nitroui/setup.sh).

export class Rand {
  constructor(public seed: number) {}
  next(): number {
    this.seed = (this.seed * 48271) % 2147483647;
    return this.seed;
  }
}

export const COUNT = 10000;
export const ROW = 52;
const WORDS = ['hey', 'so', 'I', 'was', 'thinking', 'about', 'the', 'trip', 'next', 'week',
  'do', 'you', 'want', 'to', 'grab', 'lunch', 'later', 'sounds', 'good', 'what', 'time',
  'works', 'for', 'me', 'it', 'is', 'fine', 'see', 'there', 'maybe', 'tomorrow', 'ok'];

export type Message = {id: number; text: string; sent: boolean; time: string};

const two = (n: number) => (n < 10 ? `0${n}` : `${n}`);

export function chatMessages(): Message[] {
  const r = new Rand(42);
  const out: Message[] = [];
  for (let i = 0; i < COUNT; i++) {
    const sent = r.next() % 2 === 0;
    const n = 1 + (r.next() % 30);
    const words: string[] = [];
    for (let w = 0; w < n; w++) {
      words.push(WORDS[r.next() % 32]);
    }
    const minutes = (480 + Math.floor(i / 4)) % 1440;
    out.push({id: i, text: words.join(' '), sent, time: `${two(Math.floor(minutes / 60))}:${two(minutes % 60)}`});
  }
  return out;
}

/** The message appended k-th in chat_replay: a copy of an old one, with a new id. */
export function replayMessage(all: Message[], k: number): Message {
  return {...all[(k * 7919) % COUNT], id: COUNT + k};
}

export type Cell = {id: number; label: string; hue: number};

export const gridCells = (): Cell[] =>
  Array.from({length: 1000}, (_, i) => ({id: i, label: `Cell ${i}`, hue: (i * 37) % 360}));
export const restyled = (cells: Cell[]): Cell[] => cells.map(c => ({...c, hue: (c.hue + 180) % 360}));
export const inserted = (cells: Cell[]): Cell[] => [
  ...Array.from({length: 100}, (_, k) => ({id: -1 - k, label: `New ${k}`, hue: (k * 37 + 90) % 360})),
  ...cells,
];

/** Rows of five cells, for lists that have no grid. */
export function rowsOf5(cells: Cell[]): Cell[][] {
  const rows: Cell[][] = [];
  for (let i = 0; i < cells.length; i += 5) {
    rows.push(cells.slice(i, i + 5));
  }
  return rows;
}

export function documentText(): string {
  const parts: string[] = [];
  let size = 0;
  for (let n = 0; size < 2400000; n++) {
    const block = `// line ${n}: the quick brown fox jumps over the lazy dog\nfn item_${n}(a: i64, b: i64): i64 {\n    return a * ${n % 97} + b - ${n % 13}\n}\n\n`;
    size += block.length;
    parts.push(block);
  }
  return parts.join('');
}

export type Ball = {x: number; y: number; vx: number; vy: number; r: number; color: string};

export function growBalls(balls: Ball[], r: Rand, n: number, w: number, h: number) {
  while (balls.length < n) {
    const x = ((r.next() % 10000) / 10000) * w;
    const y = ((r.next() % 10000) / 10000) * h;
    const radius = 4 + (r.next() % 9);
    const vx = (100 + (r.next() % 300)) * (r.next() % 2 === 0 ? 1 : -1);
    const vy = (100 + (r.next() % 300)) * (r.next() % 2 === 0 ? 1 : -1);
    balls.push({x, y, vx, vy, r: radius, color: hsvHex(r.next() % 360, 0.7, 0.9)});
  }
}

/** Where a ball that started at p moving at v is after t seconds, bouncing in [lo, hi]. */
export function bounce(p: number, v: number, t: number, lo: number, hi: number): number {
  const span = hi - lo;
  if (span <= 0) {
    return lo;
  }
  let u = (p - lo + v * t) % (2 * span);
  if (u < 0) {
    u += 2 * span;
  }
  return lo + (u > span ? 2 * span - u : u);
}

/** HSV (hue in degrees) as #rrggbb. */
export function hsvHex(h: number, s: number, v: number): string {
  const f = (n: number) => {
    const k = (n + h / 60) % 6;
    const c = v - v * s * Math.max(0, Math.min(k, 4 - k, 1));
    return Math.round(c * 255).toString(16).padStart(2, '0');
  };
  return `#${f(5)}${f(3)}${f(1)}`;
}

export const colors = {
  header: '#075E54', background: '#ECE5DD', sent: '#DCF8C6', received: '#FFFFFF', meta: '#667781',
  ticks: '#34B7F1', inputBar: '#F0F0F0', send: '#25D366', avatar: '#DFE5E7',
};

/** What a mode's script asks of the app. `change` triggers `name` now, makes the change, and
 * reports `shown name` once it is committed (the app's own effect). */
export type Hooks = {
  cmd: (line: string) => void;
  change: (name: string, f: () => void) => void;
  open: () => void;
  grid: () => void;
  restyle: () => void;
  insert: () => void;
  doc: (text: string) => void;
  append: (k: number) => void;
  balls: (n: number) => void;
};

const later = (seconds: number) => new Promise<void>(done => setTimeout(done, seconds * 1000));

/** The mode's script, once its first screen is committed ("ready" first). */
export async function runScript(mode: string, h: Hooks) {
  h.cmd('ready');
  switch (mode) {
    case 'list':
    case 'chat':
      await later(1);
      h.cmd('footprint footprint');
      await later(0.5);
      // The native scroll, then footprint_scrolled and done (the probe's).
      h.cmd(`scroll ${mode}`);
      break;
    case 'list_open':
      await later(1);
      h.change('list_open', h.open);
      await later(1);
      h.cmd('footprint footprint');
      h.cmd('done');
      break;
    case 'chat_replay': {
      await later(1);
      h.cmd('meter_begin chat_replay');
      let k = 0;
      const timer = setInterval(() => h.append(k++), 16);
      await later(5);
      clearInterval(timer);
      h.cmd('meter_end chat_replay');
      h.cmd(`line chat_replay_appended ${k}`);
      h.cmd('footprint footprint');
      h.cmd('done');
      break;
    }
    case 'grid':
      await later(0.5);
      h.change('grid_first', h.grid);
      await later(1);
      h.change('restyle', h.restyle);
      await later(1);
      h.change('insert', h.insert);
      await later(1);
      h.cmd('footprint footprint');
      h.cmd('done');
      break;
    case 'doc': {
      await later(0.5);
      const text = documentText();
      await later(1);
      h.change('doc_open', () => h.doc(text));
      await later(1);
      h.cmd('footprint footprint');
      h.cmd('done');
      break;
    }
    case 'balls':
      await later(1);
      await ramp(h);
      break;
  }
}

/** N grows by 500 while two 1-second windows in a row hold 57 fps of JavaScript animation
 * frames (which move the balls); four windows at one N that do not end it. */
function ramp(h: Hooks): Promise<void> {
  return new Promise(resolve => {
    let n = 500;
    let best = 0;
    let passes = 0;
    let windows = 0;
    let frames = 0;
    const start = Date.now();
    let windowStart = start;
    h.balls(n);
    const frame = () => {
      const now = Date.now();
      frames++;
      if (now - windowStart >= 1000) {
        const fps = (frames * 1000) / (now - windowStart);
        h.cmd(`line balls_${n}_fps ${fps.toFixed(2)}`);
        frames = 0;
        windowStart = now;
        windows++;
        passes = fps >= 57 ? passes + 1 : 0;
        if (passes >= 2) {
          best = n;
          n += 500;
          passes = 0;
          windows = 0;
          h.balls(n);
        } else if (windows >= 4 || now - start > 240000) {
          h.cmd(`line balls_max_n ${best}`);
          h.cmd('line balls_method js-raf');
          h.cmd('footprint footprint');
          h.cmd('done');
          resolve();
          return;
        }
      }
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
}
