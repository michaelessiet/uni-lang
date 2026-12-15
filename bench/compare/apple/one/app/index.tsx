// The benchmark's app in One, every mode (list, list_open, chat, chat_replay, grid, doc, balls,
// hot; ../../README.md, "The apps"): HTML elements and One's UI.VirtualList, which One maps
// onto UIKit (a UIScrollView the probe scrolls, text by TextKit). The script of each mode
// (components/benchCore.ts) talks to the Swift probe (native/BenchProbe/Bench.swift).
import * as UI from 'one/ui'
import { useEffect, useRef, useState } from 'react'
import { Bench } from '../native/BenchProbe/Bench.swift'
import {
  type Ball, type Cell, type Message, COUNT, ROW, Rand, bounce, chatMessages, colors, gridCells,
  growBalls, hsvHex, inserted, replayMessage, restyled, rowsOf5, runScript,
} from '../components/benchCore'
import { BENCH_MODE_OVERRIDE } from '../components/benchMode'

const cmd = (line: string) => {
  void Bench.command(line)
}

/** What `hot` shows; run_apple.py rewrites this line to time One's hot reload. */
function hotLabel(): string {
  return 'hot 0' // HOT_LABEL
}

const ROWS = Array.from({ length: COUNT }, (_, i) => i)

function Header({ title }: { title: string }) {
  return (
    <div style={{ height: 44, display: 'flex', alignItems: 'center', padding: '0 16px', backgroundColor: '#eee', borderBottom: '0.5px solid #ccc' }}>
      <p style={{ margin: 0, fontSize: 16, fontWeight: 'bold', color: '#000' }}>{title}</p>
    </div>
  )
}

function Placeholder({ text }: { text: string }) {
  return (
    <div style={{ flex: 1, display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
      <p style={{ margin: 0, fontSize: 15, color: '#888' }}>{text}</p>
    </div>
  )
}

function Row({ i }: { i: number }) {
  return (
    <div style={{ height: ROW, display: 'flex', flexDirection: 'column', justifyContent: 'center', padding: '0 16px', borderBottom: '0.5px solid #ddd' }}>
      <p style={{ margin: 0, fontSize: 15, fontWeight: 'bold', color: '#000' }}>{`Row ${i}`}</p>
      <p style={{ margin: 0, fontSize: 13, color: '#777' }}>{`Item number ${i} of ${COUNT}`}</p>
    </div>
  )
}

function Bubble({ m, maxWidth }: { m: Message; maxWidth: number }) {
  return (
    <div style={{ display: 'flex', flexDirection: 'row', justifyContent: m.sent ? 'flex-end' : 'flex-start', padding: '2px 8px' }}>
      <div style={{ maxWidth, borderRadius: 8, padding: '6px 8px', backgroundColor: m.sent ? colors.sent : colors.received }}>
        <p style={{ margin: 0, fontSize: 15, color: '#000' }}>{m.text}</p>
        <p style={{ margin: 0, marginTop: 2, fontSize: 11, color: colors.meta, textAlign: 'right' }}>
          {m.time}
          {m.sent ? <span style={{ color: colors.ticks }}> ✓✓</span> : null}
        </p>
      </div>
    </div>
  )
}

function Chat({ messages, width }: { messages: Message[]; width: number }) {
  return (
    <>
      <div style={{ height: 56, display: 'flex', flexDirection: 'row', alignItems: 'center', padding: '0 12px', backgroundColor: colors.header }}>
        <div style={{ width: 36, height: 36, borderRadius: 18, marginRight: 10, backgroundColor: colors.avatar, display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
          <p style={{ margin: 0, fontSize: 16, fontWeight: 'bold', color: colors.header }}>A</p>
        </div>
        <div>
          <p style={{ margin: 0, fontSize: 16, fontWeight: 'bold', color: '#fff' }}>Alice</p>
          <p style={{ margin: 0, fontSize: 12, color: '#fff' }}>online</p>
        </div>
      </div>
      <UI.VirtualList
        items={messages}
        itemKey={(m) => String(m.id)}
        estimatedRowHeight={60}
        followEnd
        style={{ flex: 1, backgroundColor: colors.background }}
        renderItem={(m) => <Bubble m={m} maxWidth={width - 76} />}
      />
      <div style={{ height: 52, display: 'flex', flexDirection: 'row', alignItems: 'center', padding: '0 8px', backgroundColor: colors.inputBar }}>
        <div style={{ flex: 1, height: 36, borderRadius: 18, backgroundColor: '#fff', display: 'flex', alignItems: 'center', padding: '0 14px', marginRight: 8 }}>
          <p style={{ margin: 0, fontSize: 15, color: '#888' }}>Message</p>
        </div>
        <div style={{ width: 36, height: 36, borderRadius: 18, backgroundColor: colors.send }} />
      </div>
    </>
  )
}

function Grid({ cells }: { cells: Cell[] }) {
  const rows = rowsOf5(cells)
  return (
    <UI.VirtualList
      items={rows}
      itemKey={(r) => String(r[0].id)}
      estimatedRowHeight={64}
      style={{ flex: 1 }}
      renderItem={(r) => (
        <div style={{ height: 64, display: 'flex', flexDirection: 'row', padding: '0 4px' }}>
          {r.map((c) => (
            <div key={c.id} style={{ flex: 1, display: 'flex', flexDirection: 'column', alignItems: 'center', paddingTop: 4 }}>
              <div style={{ width: 40, height: 40, borderRadius: 6, backgroundColor: hsvHex(c.hue, 0.6, 0.9) }} />
              <p style={{ margin: 0, fontSize: 12, color: '#000' }}>{c.label}</p>
            </div>
          ))}
        </div>
      )}
    />
  )
}

function Balls({ n, t, balls, size }: { n: number; t: number; balls: Ball[]; size: { w: number; h: number } }) {
  return (
    <div style={{ flex: 1, position: 'relative', overflow: 'hidden', backgroundColor: '#fff' }}>
      {balls.slice(0, n).map((b, i) => {
        const x = bounce(b.x, b.vx, t, b.r, size.w - b.r)
        const y = bounce(b.y, b.vy, t, b.r, size.h - b.r)
        return (
          <div
            key={i}
            style={{ position: 'absolute', left: x - b.r, top: y - b.r, width: b.r * 2, height: b.r * 2, borderRadius: b.r, backgroundColor: b.color }}
          />
        )
      })}
      <p style={{ position: 'absolute', left: 8, top: 8, margin: 0, fontSize: 13, fontWeight: 'bold' }}>{`${n} balls`}</p>
    </div>
  )
}

export default function BenchScreen() {
  const [mode, setMode] = useState<string | null>(BENCH_MODE_OVERRIDE || null)
  const [width, setWidth] = useState(390)
  useEffect(() => {
    if (!mode) {
      void Bench.mode().then((m: string) => setMode(m))
    }
    void Bench.screenWidth().then((w: number) => setWidth(w))
  }, [mode])
  return mode ? <Modes mode={mode} width={width} /> : <div style={{ position: 'absolute', inset: 0, backgroundColor: '#fff' }} />
}

function Modes({ mode, width }: { mode: string; width: number }) {
  const [open, setOpen] = useState(mode !== 'list_open')
  const all = useRef<Message[]>([])
  if ((mode === 'chat' || mode === 'chat_replay') && all.current.length === 0) {
    all.current = chatMessages()
  }
  const [messages, setMessages] = useState<Message[]>(all.current)
  const [cells, setCells] = useState<Cell[]>([])
  const [doc, setDoc] = useState<string | null>(null)
  const [n, setN] = useState(0)
  const [t, setT] = useState(0)
  const balls = useRef<Ball[]>([])
  const rand = useRef(new Rand(7))
  const size = { w: width, h: 600 }
  const shownName = useRef<string | null>(null)
  const label = hotLabel()

  useEffect(() => {
    if (shownName.current) {
      cmd(`shown ${shownName.current}`)
      shownName.current = null
    }
  })

  useEffect(() => {
    if (mode === 'hot') {
      cmd(`hot ${label}`)
    }
  }, [mode, label])

  useEffect(() => {
    // Hot reload runs effects again: the script runs once.
    const g = globalThis as { benchStarted?: boolean }
    if (g.benchStarted) {
      return
    }
    g.benchStarted = true
    let animating = false
    void runScript(mode, {
      cmd,
      change: (name, f) => {
        cmd(`trigger ${name}`)
        shownName.current = name
        f()
      },
      open: () => setOpen(true),
      grid: () => setCells(gridCells()),
      restyle: () => setCells((cs) => restyled(cs)),
      insert: () => setCells((cs) => inserted(cs)),
      doc: (text) => setDoc(text),
      append: (k) => setMessages((ms) => [...ms, replayMessage(all.current, k)]),
      balls: (count) => {
        growBalls(balls.current, rand.current, count, size.w, size.h)
        setN(count)
        if (!animating) {
          animating = true
          const start = Date.now()
          const frame = () => {
            setT((Date.now() - start) / 1000)
            requestAnimationFrame(frame)
          }
          requestAnimationFrame(frame)
        }
      },
    })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  let screen
  if (mode === 'chat' || mode === 'chat_replay') {
    screen = <Chat messages={messages} width={width} />
  } else if (mode === 'grid') {
    screen = (
      <>
        <Header title="Grid" />
        <Grid cells={cells} />
      </>
    )
  } else if (mode === 'doc') {
    screen = (
      <>
        <Header title="Document" />
        {doc === null ? (
          <Placeholder text="The document opens in a second." />
        ) : (
          <UI.TextArea value={doc} onValueChange={setDoc} style={{ flex: 1, fontSize: 13, fontFamily: 'Menlo' }} />
        )}
      </>
    )
  } else if (mode === 'balls') {
    screen = (
      <>
        <Header title="Balls" />
        <Balls n={n} t={t} balls={balls.current} size={size} />
      </>
    )
  } else if (mode === 'hot') {
    screen = <Placeholder text={label} />
  } else {
    screen = (
      <>
        <Header title="10,000 rows" />
        {open ? (
          <UI.VirtualList
            items={ROWS}
            itemKey={(i) => String(i)}
            estimatedRowHeight={ROW}
            style={{ flex: 1 }}
            renderItem={(i) => <Row i={i} />}
          />
        ) : (
          <Placeholder text="The list opens in a second." />
        )}
      </>
    )
  }
  return (
    <main style={{ position: 'absolute', inset: 0, display: 'flex', flexDirection: 'column', backgroundColor: '#fff', paddingTop: 'env(safe-area-inset-top)', fontFamily: 'system-ui' }}>
      {screen}
    </main>
  )
}
