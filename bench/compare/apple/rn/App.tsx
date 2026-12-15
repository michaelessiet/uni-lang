// The benchmark's apps in React Native, every mode (list, list_open, chat, chat_replay, grid,
// doc, balls, hot; ../README.md, "The apps"). Copied over the App.tsx of a fresh
// `npx @react-native-community/cli init BenchRN`; patch_ios.py links the probe
// (../probe/bench_probe.m) into the iOS app, gives this component the mode (BENCH_MODE, or the
// launch argument --bench-mode) as its `mode` property, and passes every console line that
// starts with "BENCHCMD " to the probe's bench_command (bench_probe.h).
//
// The script of each mode runs here, with the same timings as the probe's own (bench_ready):
// the probe measures the frames (after the commit, at the next display refresh) and drives the
// list's and chat's scrolls on the native UIScrollView, as in the other apps.
import React, {useEffect, useRef, useState} from 'react';
import {FlatList, StatusBar, StyleSheet, Text, TextInput, View} from 'react-native';
import {SafeAreaProvider, SafeAreaView} from 'react-native-safe-area-context';

const bench = (line: string) => console.log(`BENCHCMD ${line}`);
const later = (ms: number, f: () => void) => setTimeout(f, ms);

/** What `hot` shows; run_apple.py rewrites this line to time Fast Refresh. */
function hotLabel(): string {
  return 'hot 0'; // HOT_LABEL
}

// ---- The seeded generator and what it makes: as in ../native/Sources/Bench/BenchData.swift ----

class Rand {
  constructor(public seed: number) {}
  next(): number {
    this.seed = (this.seed * 48271) % 2147483647;
    return this.seed;
  }
}

const COUNT = 10000;
const ROW = 52;
const WORDS = ['hey', 'so', 'I', 'was', 'thinking', 'about', 'the', 'trip', 'next', 'week',
  'do', 'you', 'want', 'to', 'grab', 'lunch', 'later', 'sounds', 'good', 'what', 'time',
  'works', 'for', 'me', 'it', 'is', 'fine', 'see', 'there', 'maybe', 'tomorrow', 'ok'];

type Message = {id: number; text: string; sent: boolean; time: string};

const two = (n: number) => (n < 10 ? `0${n}` : `${n}`);

function chatMessages(): Message[] {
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

type Cell = {id: number; label: string; hue: number};

const gridCells = (): Cell[] =>
  Array.from({length: 1000}, (_, i) => ({id: i, label: `Cell ${i}`, hue: (i * 37) % 360}));

function documentText(): string {
  const parts: string[] = [];
  let size = 0;
  for (let n = 0; size < 2400000; n++) {
    const block = `// line ${n}: the quick brown fox jumps over the lazy dog\nfn item_${n}(a: i64, b: i64): i64 {\n    return a * ${n % 97} + b - ${n % 13}\n}\n\n`;
    size += block.length;
    parts.push(block);
  }
  return parts.join('');
}

type Ball = {x: number; y: number; vx: number; vy: number; r: number; hue: number};

function growBalls(balls: Ball[], r: Rand, n: number, w: number, h: number) {
  while (balls.length < n) {
    const x = ((r.next() % 10000) / 10000) * w;
    const y = ((r.next() % 10000) / 10000) * h;
    const radius = 4 + (r.next() % 9);
    const vx = (100 + (r.next() % 300)) * (r.next() % 2 === 0 ? 1 : -1);
    const vy = (100 + (r.next() % 300)) * (r.next() % 2 === 0 ? 1 : -1);
    balls.push({x, y, vx, vy, r: radius, hue: r.next() % 360});
  }
}

/** Where a ball that started at p moving at v is after t seconds, bouncing in [lo, hi]. */
function bounce(p: number, v: number, t: number, lo: number, hi: number): number {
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

// ---- Screens ---------------------------------------------------------------------------------

function Header({title}: {title: string}) {
  return (
    <View style={styles.header}>
      <Text style={styles.headerText}>{title}</Text>
    </View>
  );
}

function Placeholder({text}: {text: string}) {
  return (
    <View style={styles.center}>
      <Text style={styles.placeholder}>{text}</Text>
    </View>
  );
}

function Row({i}: {i: number}) {
  return (
    <View style={styles.row}>
      <Text style={styles.title}>{`Row ${i}`}</Text>
      <Text style={styles.sub}>{`Item number ${i} of ${COUNT}`}</Text>
    </View>
  );
}

const DATA = Array.from({length: COUNT}, (_, i) => i);

function List10k() {
  return (
    <FlatList
      data={DATA}
      keyExtractor={i => String(i)}
      renderItem={({item}) => <Row i={item} />}
      getItemLayout={(_, index) => ({length: ROW, offset: ROW * index, index})}
    />
  );
}

function ListScreen({open}: {open: boolean}) {
  return (
    <>
      <Header title="10,000 rows" />
      {open ? <List10k /> : <Placeholder text="The list opens in a second." />}
    </>
  );
}

const Bubble = React.memo(function Bubble({m}: {m: Message}) {
  return (
    <View style={[styles.bubbleRow, m.sent ? styles.sentRow : styles.receivedRow]}>
      <View style={[styles.bubble, m.sent ? styles.sent : styles.received]}>
        <Text style={styles.bubbleText}>{m.text}</Text>
        <Text style={styles.meta}>
          {m.time}
          {m.sent ? <Text style={styles.ticks}> ✓✓</Text> : null}
        </Text>
      </View>
    </View>
  );
});

function ChatScreen({messages}: {messages: Message[]}) {
  // Newest first, drawn upside down: a chat's usual FlatList.
  const reversed = [...messages].reverse();
  return (
    <>
      <View style={styles.chatHeader}>
        <View style={styles.avatar}>
          <Text style={styles.avatarText}>A</Text>
        </View>
        <View>
          <Text style={styles.name}>Alice</Text>
          <Text style={styles.online}>online</Text>
        </View>
      </View>
      <FlatList
        style={styles.chat}
        inverted
        data={reversed}
        keyExtractor={m => String(m.id)}
        renderItem={({item}) => <Bubble m={item} />}
        contentContainerStyle={styles.chatContent}
      />
      <View style={styles.inputBar}>
        <View style={styles.input}>
          <Text style={styles.inputText}>Message</Text>
        </View>
        <View style={styles.send} />
      </View>
    </>
  );
}

function hsl(hue: number, s: number, l: number) {
  return `hsl(${hue}, ${s}%, ${l}%)`;
}

function GridScreen({cells}: {cells: Cell[]}) {
  return (
    <>
      <Header title="Grid" />
      <FlatList
        data={cells}
        numColumns={5}
        keyExtractor={c => String(c.id)}
        contentContainerStyle={styles.gridContent}
        renderItem={({item}) => (
          <View style={styles.cell}>
            {/* HSB(h, 0.6, 0.9) is HSL(h, 73 %, 63 %) */}
            <View style={[styles.square, {backgroundColor: hsl(item.hue, 73, 63)}]} />
            <Text style={styles.cellText}>{item.label}</Text>
          </View>
        )}
      />
    </>
  );
}

function DocScreen({doc}: {doc: string | null}) {
  return (
    <>
      <Header title="Document" />
      {doc === null ? (
        <Placeholder text="The document opens in a second." />
      ) : (
        <TextInput style={styles.doc} multiline defaultValue={doc} scrollEnabled />
      )}
    </>
  );
}

/** One View per ball, moved by a state change each animation frame: React Native's way without
 * a drawing library. */
function BallsScreen({n, t, balls, size}: {n: number; t: number; balls: Ball[]; size: {w: number; h: number}}) {
  const shown = balls.slice(0, n);
  return (
    <>
      <Header title="Balls" />
      <View style={styles.balls} onLayout={e => {
        size.w = e.nativeEvent.layout.width;
        size.h = e.nativeEvent.layout.height;
      }}>
        {shown.map((b, i) => {
          const x = bounce(b.x, b.vx, t, b.r, size.w - b.r);
          const y = bounce(b.y, b.vy, t, b.r, size.h - b.r);
          return (
            <View
              key={i}
              style={{position: 'absolute', left: x - b.r, top: y - b.r, width: b.r * 2, height: b.r * 2,
                borderRadius: b.r, backgroundColor: `hsl(${b.hue}, 76%, 58%)`}}
            />
          );
        })}
        <Text style={styles.count}>{`${n} balls`}</Text>
      </View>
    </>
  );
}

// ---- The app and its script --------------------------------------------------------------------

export default function App({mode = 'list'}: {mode?: string}) {
  const [open, setOpen] = useState(mode !== 'list_open');
  const all = useRef<Message[]>([]);
  if ((mode === 'chat' || mode === 'chat_replay') && all.current.length === 0) {
    all.current = chatMessages();
  }
  const [messages, setMessages] = useState<Message[]>(all.current);
  const [cells, setCells] = useState<Cell[]>([]);
  const [doc, setDoc] = useState<string | null>(null);
  const [n, setN] = useState(0);
  const [t, setT] = useState(0);
  const balls = useRef<Ball[]>([]);
  const rand = useRef(new Rand(7));
  const size = useRef({w: 400, h: 600});
  const shownName = useRef<string | null>(null);
  const label = hotLabel();

  // After a change's render is committed: the probe waits for the native commit and a refresh.
  useEffect(() => {
    if (shownName.current) {
      bench(`shown ${shownName.current}`);
      shownName.current = null;
    }
  });
  const change = (name: string, f: () => void) => {
    bench(`trigger ${name}`);
    shownName.current = name;
    f();
  };

  useEffect(() => {
    if (mode === 'hot') {
      bench(`hot ${label}`);
    }
  }, [mode, label]);

  useEffect(() => {
    // Fast Refresh runs effects again after an edit (mode hot): the script runs once.
    const g = globalThis as {benchStarted?: boolean};
    if (g.benchStarted) {
      return;
    }
    g.benchStarted = true;
    bench('ready');
    if (mode === 'list' || mode === 'chat') {
      later(1000, () => bench('footprint footprint'));
      later(1500, () => bench(`scroll ${mode}`));
    } else if (mode === 'list_open') {
      later(1000, () => change('list_open', () => setOpen(true)));
      later(2000, () => {
        bench('footprint footprint');
        bench('done');
      });
    } else if (mode === 'chat_replay') {
      later(1000, () => {
        bench('footprint footprint_before');
        bench('meter_begin chat_replay');
        let k = 0;
        const timer = setInterval(() => {
          const m = all.current[(k * 7919) % COUNT];
          const next = {...m, id: COUNT + k};
          k++;
          setMessages(ms => [...ms, next]);
        }, 16);
        later(5000, () => {
          clearInterval(timer);
          bench('meter_end chat_replay');
          bench(`line chat_replay_appended ${k}`);
          bench('footprint footprint');
          bench('done');
        });
      });
    } else if (mode === 'grid') {
      later(500, () => change('grid_first', () => setCells(gridCells())));
      later(1500, () => change('restyle', () => setCells(cs => cs.map(c => ({...c, hue: (c.hue + 180) % 360})))));
      later(2500, () =>
        change('insert', () =>
          setCells(cs => [
            ...Array.from({length: 100}, (_, k) => ({id: -1 - k, label: `New ${k}`, hue: (k * 37 + 90) % 360})),
            ...cs,
          ]),
        ),
      );
      later(3500, () => {
        bench('footprint footprint');
        bench('done');
      });
    } else if (mode === 'doc') {
      let text = '';
      later(500, () => {
        text = documentText();
      });
      later(1500, () => change('doc_open', () => setDoc(text)));
      later(2500, () => {
        bench('footprint footprint');
        bench('done');
      });
    } else if (mode === 'balls') {
      later(1000, () => runBalls());
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  /** The balls' ramp, by animation frames (JavaScript's frames, which move the balls): N grows
   * by the step while two 1-second windows in a row hold 57 fps; four that do not end it. */
  const runBalls = () => {
    let count = 500;
    let best = 0;
    let passes = 0;
    let windows = 0;
    let frames = 0;
    const start = Date.now();
    let windowStart = start;
    const setCount = (c: number) => {
      growBalls(balls.current, rand.current, c, size.current.w, size.current.h);
      setN(c);
    };
    setCount(count);
    const frame = () => {
      const now = Date.now();
      frames++;
      setT((now - start) / 1000);
      if (now - windowStart >= 1000) {
        const fps = (frames * 1000) / (now - windowStart);
        bench(`line balls_${count}_fps ${fps.toFixed(2)}`);
        frames = 0;
        windowStart = now;
        windows++;
        passes = fps >= 57 ? passes + 1 : 0;
        if (passes >= 2) {
          best = count;
          count += 500;
          passes = 0;
          windows = 0;
          setCount(count);
        } else if (windows >= 4 || now - start > 240000) {
          bench(`line balls_max_n ${best}`);
          bench('line balls_method js-raf');
          bench('footprint footprint');
          bench('done');
          return;
        }
      }
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  };

  let screen: React.ReactNode;
  if (mode === 'chat' || mode === 'chat_replay') {
    screen = <ChatScreen messages={messages} />;
  } else if (mode === 'grid') {
    screen = <GridScreen cells={cells} />;
  } else if (mode === 'doc') {
    screen = <DocScreen doc={doc} />;
  } else if (mode === 'balls') {
    screen = <BallsScreen n={n} t={t} balls={balls.current} size={size.current} />;
  } else if (mode === 'hot') {
    screen = <Placeholder text={label} />;
  } else {
    screen = <ListScreen open={open} />;
  }
  return (
    <SafeAreaProvider>
      <SafeAreaView style={styles.screen} edges={['top']}>
        <StatusBar barStyle="dark-content" />
        {screen}
      </SafeAreaView>
    </SafeAreaProvider>
  );
}

const styles = StyleSheet.create({
  screen: {flex: 1, backgroundColor: '#fff'},
  header: {
    height: 44,
    justifyContent: 'center',
    paddingHorizontal: 16,
    backgroundColor: '#eee',
    borderBottomWidth: StyleSheet.hairlineWidth,
    borderBottomColor: '#ccc',
  },
  headerText: {fontSize: 16, fontWeight: 'bold', color: '#000'},
  center: {flex: 1, alignItems: 'center', justifyContent: 'center'},
  placeholder: {fontSize: 15, color: '#888'},
  row: {
    height: ROW,
    justifyContent: 'center',
    paddingHorizontal: 16,
    borderBottomWidth: StyleSheet.hairlineWidth,
    borderBottomColor: '#ddd',
  },
  title: {fontSize: 15, fontWeight: 'bold', color: '#000'},
  sub: {fontSize: 13, color: '#777'},
  chatHeader: {height: 56, flexDirection: 'row', alignItems: 'center', paddingHorizontal: 12, backgroundColor: '#075E54'},
  avatar: {width: 36, height: 36, borderRadius: 18, backgroundColor: '#DFE5E7', alignItems: 'center', justifyContent: 'center', marginRight: 10},
  avatarText: {fontSize: 16, fontWeight: 'bold', color: '#075E54'},
  name: {fontSize: 16, fontWeight: 'bold', color: '#fff'},
  online: {fontSize: 12, color: '#fff'},
  chat: {flex: 1, backgroundColor: '#ECE5DD'},
  chatContent: {paddingVertical: 6},
  bubbleRow: {flexDirection: 'row', paddingHorizontal: 8, paddingVertical: 2},
  sentRow: {justifyContent: 'flex-end', paddingLeft: 68},
  receivedRow: {justifyContent: 'flex-start', paddingRight: 68},
  bubble: {borderRadius: 8, paddingHorizontal: 8, paddingVertical: 6, flexShrink: 1},
  sent: {backgroundColor: '#DCF8C6'},
  received: {backgroundColor: '#FFFFFF'},
  bubbleText: {fontSize: 15, color: '#000'},
  meta: {fontSize: 11, color: '#667781', alignSelf: 'flex-end', marginTop: 2},
  ticks: {color: '#34B7F1'},
  inputBar: {height: 52, flexDirection: 'row', alignItems: 'center', paddingHorizontal: 8, backgroundColor: '#F0F0F0'},
  input: {flex: 1, height: 36, borderRadius: 18, backgroundColor: '#fff', justifyContent: 'center', paddingHorizontal: 14, marginRight: 8},
  inputText: {fontSize: 15, color: '#888'},
  send: {width: 36, height: 36, borderRadius: 18, backgroundColor: '#25D366'},
  gridContent: {padding: 4},
  cell: {flex: 1, height: 64, margin: 4, alignItems: 'center'},
  square: {width: 40, height: 40, borderRadius: 6},
  cellText: {fontSize: 12, color: '#000', marginTop: 4},
  doc: {flex: 1, fontSize: 13, fontFamily: 'Menlo', padding: 8, textAlignVertical: 'top'},
  balls: {flex: 1, backgroundColor: '#fff', overflow: 'hidden'},
  count: {position: 'absolute', left: 8, top: 8, fontSize: 13, fontWeight: 'bold'},
});
