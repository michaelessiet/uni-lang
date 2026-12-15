// The benchmark's app in NitroUI, every mode (list, list_open, chat, chat_replay, grid, doc,
// balls, hot; ../README.md, "The apps"): NitroUI's View, Text, List (a UICollectionView with
// recycled cells) and TextInput. setup.sh copies it over the starter's src/App.tsx. Each
// mode's script (benchCore.ts) talks to the Swift probe through the Nitro module "Bench"
// (Bench/HybridBench.swift).
import { Bench } from 'app-bench'
import { useEffect, useRef, useState } from 'react'
import { List, ListDataSource, type ListRenderers, Text, TextInput, View } from 'nitro-ui-renderer'
import {
  type Ball, type Cell, type Message, COUNT, ROW, Rand, bounce, chatMessages, colors, gridCells,
  growBalls, hsvHex, inserted, replayMessage, restyled, rowsOf5, runScript,
} from './benchCore'

const probe = new Bench()
const cmd = (line: string) => probe.command(line)

/** The mode when the app cannot be given one (the dev server's build): run_apple.py writes
 * 'hot' here for the hot-reload run and '' back after it. */
const BENCH_MODE_OVERRIDE = ''

/** What `hot` shows; run_apple.py rewrites this line to time Fast Refresh. */
function hotLabel(): string {
  return 'hot 0' // HOT_LABEL
}

const TOP = 54 // below the status bar and the Dynamic Island

type Rows = {
  row: number
  msg: Message
  cells: Cell[]
}

const renderers: ListRenderers<Rows> = {
  row: ({ item }) => (
    <View layout={{ height: ROW, justifyContent: 'center', paddingHorizontal: 16, borderWidth: 0 }} style={{ background: '#ffffff' }}>
      <Text fontSize={15} fontWeight="bold" numberOfLines={1}>{`Row ${item.data}`}</Text>
      <Text fontSize={13} color="#777777" numberOfLines={1}>{`Item number ${item.data} of ${COUNT}`}</Text>
    </View>
  ),
  msg: ({ item }) => {
    const m = item.data
    return (
      <View layout={{ flexDirection: 'row', justifyContent: m.sent ? 'flex-end' : 'flex-start', paddingHorizontal: 8, paddingVertical: 2 }}>
        <View
          layout={{ maxWidth: probe.screenWidth() - 76, paddingHorizontal: 8, paddingVertical: 6 }}
          style={{ background: m.sent ? colors.sent : colors.received, cornerRadius: 8 }}
        >
          <Text fontSize={15}>{m.text}</Text>
          <Text fontSize={11} color={colors.meta} textAlign="end">{m.sent ? `${m.time} ✓✓` : m.time}</Text>
        </View>
      </View>
    )
  },
  cells: ({ item }) => (
    <View layout={{ height: 64, flexDirection: 'row', paddingHorizontal: 4 }}>
      {item.data.map((c) => (
        <View key={c.id} layout={{ flex: 1, alignItems: 'center', paddingTop: 4 }}>
          <View layout={{ width: 40, height: 40 }} style={{ background: hsvHex(c.hue, 0.6, 0.9), cornerRadius: 6 }} />
          <Text fontSize={12} numberOfLines={1}>{c.label}</Text>
        </View>
      ))}
    </View>
  ),
}

function Header({ title }: { title: string }) {
  return (
    <View layout={{ height: 44, justifyContent: 'center', paddingHorizontal: 16 }} style={{ background: '#eeeeee' }}>
      <Text fontSize={16} fontWeight="bold">{title}</Text>
    </View>
  )
}

function Placeholder({ text }: { text: string }) {
  return (
    <View layout={{ flex: 1, justifyContent: 'center', alignItems: 'center' }}>
      <Text fontSize={15} color="#888888">{text}</Text>
    </View>
  )
}

function source(): ListDataSource<Rows> {
  return new ListDataSource<Rows>({
    isContentEqualByType: {
      row: (a, b) => a.data === b.data,
      msg: (a, b) => a.data.id === b.data.id,
      cells: (a, b) => a.data.length === b.data.length && a.data.every((c, i) => c.id === b.data[i].id && c.hue === b.data[i].hue),
    },
  })
}

export function App() {
  const mode = BENCH_MODE_OVERRIDE || probe.mode()
  const [open, setOpen] = useState(mode !== 'list_open')
  const [rows] = useState(() => {
    const s = source()
    s.replaceData(Array.from({ length: COUNT }, (_, i) => ({ type: 'row' as const, key: String(i), data: i, height: ROW })))
    return s
  })
  const all = useRef<Message[]>([])
  const [chat] = useState(() => {
    const s = source()
    if (mode === 'chat' || mode === 'chat_replay') {
      all.current = chatMessages()
      s.replaceData(all.current.map((m) => ({ type: 'msg' as const, key: String(m.id), data: m })))
    }
    return s
  })
  const [lastKey, setLastKey] = useState(String(COUNT - 1))
  // The chat starts at its newest message; the anchor lets go before the scripted scroll.
  const [anchored, setAnchored] = useState(true)
  const cells = useRef<Cell[]>([])
  const [grid] = useState(source)
  const [doc, setDoc] = useState<string | null>(null)
  const [n, setN] = useState(0)
  const [t, setT] = useState(0)
  const balls = useRef<Ball[]>([])
  const rand = useRef(new Rand(7))
  const size = { w: probe.screenWidth(), h: 600 }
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
    const g = globalThis as { benchStarted?: boolean }
    if (g.benchStarted) {
      return
    }
    g.benchStarted = true
    if (mode === 'chat') {
      setTimeout(() => setAnchored(false), 1200)
    }
    const setGrid = (next: Cell[]) => {
      cells.current = next
      grid.replaceData(rowsOf5(next).map((r) => ({ type: 'cells' as const, key: String(r[0].id), data: r, height: 64 })))
    }
    let animating = false
    void runScript(mode, {
      cmd,
      change: (name, f) => {
        cmd(`trigger ${name}`)
        shownName.current = name
        f()
      },
      open: () => setOpen(true),
      grid: () => setGrid(gridCells()),
      restyle: () => setGrid(restyled(cells.current)),
      insert: () => setGrid(inserted(cells.current)),
      doc: (text) => setDoc(text),
      append: (k) => {
        const m = replayMessage(all.current, k)
        chat.insertItem(chat.itemCount, { type: 'msg', key: String(m.id), data: m })
        setLastKey(String(m.id))
      },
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
    screen = (
      <>
        <View layout={{ height: 56, flexDirection: 'row', alignItems: 'center', paddingHorizontal: 12 }} style={{ background: colors.header }}>
          <View layout={{ width: 36, height: 36, marginRight: 10, justifyContent: 'center', alignItems: 'center' }} style={{ background: colors.avatar, cornerRadius: 18 }}>
            <Text fontSize={16} fontWeight="bold" color={colors.header}>A</Text>
          </View>
          <View>
            <Text fontSize={16} fontWeight="bold" color="#ffffff">Alice</Text>
            <Text fontSize={12} color="#ffffff">online</Text>
          </View>
        </View>
        <View layout={{ flex: 1 }} style={{ background: colors.background }}>
          <List
            dataSource={chat}
            renderers={renderers}
            estimatedItemSize={60}
            anchorItem={anchored ? { type: 'msg', key: lastKey, alignment: 1 } : undefined}
            layout={{ flex: 1 }}
          />
        </View>
        <View layout={{ height: 52, flexDirection: 'row', alignItems: 'center', paddingHorizontal: 8 }} style={{ background: colors.inputBar }}>
          <View layout={{ flex: 1, height: 36, justifyContent: 'center', paddingHorizontal: 14, marginRight: 8 }} style={{ background: '#ffffff', cornerRadius: 18 }}>
            <Text fontSize={15} color="#888888">Message</Text>
          </View>
          <View layout={{ width: 36, height: 36 }} style={{ background: colors.send, cornerRadius: 18 }} />
        </View>
      </>
    )
  } else if (mode === 'grid') {
    screen = (
      <>
        <Header title="Grid" />
        <List dataSource={grid} renderers={renderers} estimatedItemSize={64} layout={{ flex: 1 }} />
      </>
    )
  } else if (mode === 'doc') {
    screen = (
      <>
        <Header title="Document" />
        {doc === null ? (
          <Placeholder text="The document opens in a second." />
        ) : (
          <TextInput multiline defaultValue={doc} layout={{ flex: 1, padding: 8 }} />
        )}
      </>
    )
  } else if (mode === 'balls') {
    screen = (
      <>
        <Header title="Balls" />
        <View layout={{ flex: 1, overflow: 'hidden' }}>
          {balls.current.slice(0, n).map((b, i) => (
            <View
              key={i}
              layout={{ position: 'absolute', left: bounce(b.x, b.vx, t, b.r, size.w - b.r) - b.r, top: bounce(b.y, b.vy, t, b.r, size.h - b.r) - b.r, width: b.r * 2, height: b.r * 2 }}
              style={{ background: b.color, cornerRadius: b.r }}
            />
          ))}
          <View layout={{ position: 'absolute', left: 8, top: 8 }}>
            <Text fontSize={13} fontWeight="bold">{`${n} balls`}</Text>
          </View>
        </View>
      </>
    )
  } else if (mode === 'hot') {
    screen = <Placeholder text={label} />
  } else {
    screen = (
      <>
        <Header title="10,000 rows" />
        {open ? <List dataSource={rows} renderers={renderers} estimatedItemSize={ROW} layout={{ flex: 1 }} /> : <Placeholder text="The list opens in a second." />}
      </>
    )
  }
  return (
    <View layout={{ flex: 1, paddingTop: TOP }} style={{ background: '#ffffff' }}>
      {screen}
    </View>
  )
}
