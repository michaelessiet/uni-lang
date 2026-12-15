// The benchmark's apps in SwiftUI, one source for macOS and iOS, every mode (BENCH_MODE: list,
// list_open, chat, chat_replay, grid, doc, balls; ../../../README.md, "The apps"). On macOS the
// window's content is 400x700; on iOS it fills the screen. The probe (../../../probe) times the
// first frame and runs the mode's script; this app does what it asks.
import SwiftUI
#if canImport(Bench)
import Bench
#endif
#if canImport(BenchProbe)
import BenchProbe
#endif

let rowCount = 10_000

@main
struct BenchApp: App {
    var body: some Scene {
        WindowGroup("Bench") {
            Root()
        }
        #if os(macOS)
        .windowResizability(.contentSize)
        #endif
    }
}

/// What the probe's script changes.
final class Model: ObservableObject {
    @Published var listOpen = false
    @Published var messages: [Message] = []
    @Published var cells: [Cell] = []
    @Published var doc = ""
    @Published var docShown = false
    @Published var ballCount = 0
    let field = BallField()
    var prepared = ""
    var all: [Message] = []

    init() {
        let mode = Probe.mode
        if mode == "chat" || mode == "chat_replay" {
            all = chatMessages()
            messages = all
        }
    }

    func handle(_ action: String, _ arg: Int) {
        switch action {
        case "open": listOpen = true
        case "grid": cells = gridCells()
        case "restyle": cells = restyled(cells)
        case "insert": cells = inserted(cells)
        case "doc_prepare": prepared = documentText()
        case "doc":
            doc = prepared
            docShown = true
        case "append": messages.append(replayMessage(arg, from: all))
        case "balls": ballCount = arg
        default: break
        }
    }
}

struct Root: View {
    @StateObject private var model = Model()

    var body: some View {
        screen
            #if os(macOS)
            .frame(width: 400, height: 700)
            #endif
            .onAppear {
                let m = model
                Probe.install { action, arg in m.handle(action, arg) }
                Probe.ready()
            }
    }

    @ViewBuilder private var screen: some View {
        switch Probe.mode {
        case "list_open":
            if model.listOpen {
                ListScreen()
            } else {
                EmptyScreen(title: "10,000 rows", text: "The list opens in a second.")
            }
        case "chat", "chat_replay": ChatScreen(model: model)
        case "grid": GridScreen(model: model)
        case "doc": DocScreen(model: model)
        case "balls": BallsScreen(model: model)
        default: ListScreen()
        }
    }
}

struct Header: View {
    let title: String

    var body: some View {
        VStack(spacing: 0) {
            Text(verbatim: title)
                .font(.system(size: 16, weight: .bold))
                .foregroundColor(.black)
                .padding(.horizontal, 16)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .background(Color(white: 0.93))
            Divider()
        }
    }
}

struct EmptyScreen: View {
    let title: String
    let text: String

    var body: some View {
        VStack(spacing: 0) {
            Header(title: title)
            Text(verbatim: text)
                .font(.system(size: 15))
                .foregroundColor(.secondary)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Color.white)
    }
}

// ---- list ----------------------------------------------------------------------------------

struct ListScreen: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Header(title: "10,000 rows")
            List(0..<rowCount, id: \.self) { i in
                RowView(i: i)
                    .listRowInsets(EdgeInsets(top: 0, leading: 16, bottom: 0, trailing: 16))
            }
            .listStyle(.plain)
            .environment(\.defaultMinListRowHeight, 52)
        }
    }
}

struct RowView: View {
    let i: Int

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: "Row \(i)")
                .font(.system(size: 15, weight: .bold))
            Text(verbatim: "Item number \(i) of \(rowCount)")
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, minHeight: 52, alignment: .leading)
    }
}

// ---- chat ----------------------------------------------------------------------------------

func color(_ hex: Int) -> Color {
    let (r, g, b) = rgb(hex)
    return Color(red: r, green: g, blue: b)
}

struct ChatScreen: View {
    @ObservedObject var model: Model

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Circle().fill(color(ChatColor.avatar)).frame(width: 36, height: 36)
                    .overlay(Text(verbatim: "A").font(.system(size: 16, weight: .bold)).foregroundColor(color(ChatColor.header)))
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: "Alice").font(.system(size: 16, weight: .bold)).foregroundColor(.white)
                    Text(verbatim: "online").font(.system(size: 12)).foregroundColor(.white)
                }
                Spacer()
            }
            .padding(.horizontal, 12)
            .frame(height: 56)
            .background(color(ChatColor.header))
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 4) {
                        ForEach(model.messages) { m in
                            BubbleRow(m: m).id(m.id)
                        }
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 8)
                }
                .defaultScrollAnchor(.bottom)
                .background(color(ChatColor.background))
                .onChange(of: model.messages.count) { _ in
                    if let last = model.messages.last {
                        proxy.scrollTo(last.id, anchor: .bottom)
                    }
                }
            }
            HStack(spacing: 8) {
                Text(verbatim: "Message").font(.system(size: 15)).foregroundColor(.gray)
                    .padding(.horizontal, 14)
                    .frame(maxWidth: .infinity, minHeight: 36, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 18).fill(Color.white))
                Circle().fill(color(ChatColor.send)).frame(width: 36, height: 36)
            }
            .padding(.horizontal, 8)
            .frame(height: 52)
            .background(color(ChatColor.inputBar))
        }
    }
}

struct BubbleRow: View {
    let m: Message

    var body: some View {
        HStack(spacing: 0) {
            if m.sent {
                Spacer(minLength: 60)
            }
            VStack(alignment: .trailing, spacing: 2) {
                Text(verbatim: m.text)
                    .font(.system(size: 15))
                    .foregroundColor(.black)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .fixedSize(horizontal: false, vertical: true)
                HStack(spacing: 3) {
                    Text(verbatim: m.time).font(.system(size: 11)).foregroundColor(color(ChatColor.meta))
                    if m.sent {
                        Text(verbatim: "✓✓").font(.system(size: 11)).foregroundColor(color(ChatColor.ticks))
                    }
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
            .background(RoundedRectangle(cornerRadius: 8).fill(color(m.sent ? ChatColor.sent : ChatColor.received)))
            .fixedSize(horizontal: true, vertical: false)
            .frame(maxWidth: .infinity, alignment: m.sent ? .trailing : .leading)
            if !m.sent {
                Spacer(minLength: 60)
            }
        }
    }
}

// ---- grid ----------------------------------------------------------------------------------

struct GridScreen: View {
    @ObservedObject var model: Model
    private let columns = Array(repeating: GridItem(.flexible(), spacing: 8), count: gridColumns)

    var body: some View {
        VStack(spacing: 0) {
            Header(title: "Grid")
            ScrollView {
                LazyVGrid(columns: columns, spacing: 8) {
                    ForEach(model.cells) { c in
                        VStack(spacing: 4) {
                            RoundedRectangle(cornerRadius: 6)
                                .fill(Color(hue: c.hue / 360, saturation: 0.6, brightness: 0.9))
                                .frame(width: 40, height: 40)
                            Text(verbatim: c.label).font(.system(size: 12)).foregroundColor(.black)
                        }
                        .frame(height: 64)
                    }
                }
                .padding(8)
            }
        }
        .background(Color.white)
    }
}

// ---- doc -----------------------------------------------------------------------------------

struct DocScreen: View {
    @ObservedObject var model: Model

    var body: some View {
        VStack(spacing: 0) {
            Header(title: "Document")
            if model.docShown {
                TextEditor(text: $model.doc)
                    .font(.system(size: 13, design: .monospaced))
            } else {
                Text(verbatim: "The document opens in a second.")
                    .font(.system(size: 15)).foregroundColor(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .background(Color.white)
    }
}

// ---- balls ---------------------------------------------------------------------------------

/// One Canvas, drawn at each refresh by a TimelineView: SwiftUI's fastest way.
struct BallsScreen: View {
    @ObservedObject var model: Model

    var body: some View {
        let n = model.ballCount
        let field = model.field
        TimelineView(.animation) { context in
            Canvas { gc, size in
                field.resize(n, width: size.width, height: size.height)
                field.step(now: context.date.timeIntervalSinceReferenceDate, width: size.width, height: size.height)
                for b in field.balls {
                    let rect = CGRect(x: b.x - b.r, y: b.y - b.r, width: b.r * 2, height: b.r * 2)
                    gc.fill(Path(ellipseIn: rect), with: .color(BallColors.of(b.hue)))
                }
            }
        }
        .background(Color.white)
        .overlay(alignment: .topLeading) {
            Text(verbatim: "\(n) balls").font(.system(size: 13, weight: .bold)).padding(8)
        }
    }
}

enum BallColors {
    static var cache: [Color] = (0..<360).map { Color(hue: Double($0) / 360, saturation: 0.7, brightness: 0.9) }

    static func of(_ hue: Double) -> Color {
        cache[Int(hue) % 360]
    }
}
