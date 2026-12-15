// The benchmark's apps in AppKit, every mode (BENCH_MODE: list, list_open, chat, chat_replay,
// grid, doc, balls; ../../../README.md, "The apps"): a 400x700 window titled "Bench" with a
// header and the mode's content. The probe (../../../probe) times the first frame and runs the
// mode's script; this app does what it asks.
import AppKit
#if canImport(Bench)
import Bench
#endif
#if canImport(BenchProbe)
import BenchProbe
#endif

let rowCount = 10_000
let width: CGFloat = 400, height: CGFloat = 700

@main
@MainActor
enum Main {
    static func main() {
        let app = NSApplication.shared
        let delegate = AppDelegate()
        app.delegate = delegate
        app.setActivationPolicy(.regular)
        // The application holds its delegate weakly.
        withExtendedLifetime(delegate) {
            app.run()
        }
    }
}

func color(_ hex: Int) -> NSColor {
    let (r, g, b) = rgb(hex)
    return NSColor(srgbRed: r, green: g, blue: b, alpha: 1)
}

/// A view whose y grows downwards, as on the other systems.
class Flipped: NSView {
    override var isFlipped: Bool { true }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var window: NSWindow?
    private var screen: Screen?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: height),
                              styleMask: [.titled, .closable, .miniaturizable],
                              backing: .buffered, defer: false)
        window.title = "Bench"
        window.isReleasedWhenClosed = false
        let screen: Screen
        switch Probe.mode {
        case "list_open": screen = ListOpenScreen()
        case "chat", "chat_replay": screen = ChatScreen()
        case "grid": screen = GridScreen()
        case "doc": screen = DocScreen()
        case "balls": screen = BallsScreen()
        default: screen = ListScreen()
        }
        window.contentView = screen.root
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        self.window = window
        self.screen = screen
        Probe.install { action, arg in screen.handle(action, arg) }
        Probe.ready()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}

/// A screen: a header bar over the mode's content area.
@MainActor
class Screen: NSObject {
    let root = Flipped(frame: NSRect(x: 0, y: 0, width: width, height: height))
    var content: NSView
    var barHeight: CGFloat { 44 }

    init(title: String) {
        content = Flipped(frame: .zero)
        super.init()
        let bar = header(title)
        bar.frame = NSRect(x: 0, y: 0, width: width, height: barHeight)
        root.addSubview(bar)
        content.frame = NSRect(x: 0, y: barHeight, width: width, height: height - barHeight)
        content.autoresizingMask = [.width, .height]
        root.addSubview(content)
    }

    func header(_ title: String) -> NSView {
        let bar = Flipped()
        bar.wantsLayer = true
        bar.layer?.backgroundColor = NSColor(white: 0.93, alpha: 1).cgColor
        let label = NSTextField(labelWithString: title)
        label.font = .boldSystemFont(ofSize: 16)
        label.textColor = .black
        label.sizeToFit()
        label.frame.origin = NSPoint(x: 16, y: ((44 - label.frame.height) / 2).rounded())
        bar.addSubview(label)
        return bar
    }

    func handle(_ action: String, _ arg: Int) {}

    func fill(_ child: NSView) {
        child.frame = content.bounds
        child.autoresizingMask = [.width, .height]
        content.addSubview(child)
    }

    func placeholder(_ text: String) -> NSTextField {
        let label = NSTextField(labelWithString: text)
        label.font = .systemFont(ofSize: 15)
        label.textColor = .secondaryLabelColor
        label.alignment = .center
        label.frame = NSRect(x: 0, y: content.bounds.height / 2 - 10, width: content.bounds.width, height: 20)
        label.autoresizingMask = [.width]
        content.addSubview(label)
        return label
    }

    /// A scroll view holding `table`, which has one column the width of the view.
    func scrolling(_ table: NSTableView) -> NSScrollView {
        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("c"))
        column.resizingMask = .autoresizingMask
        table.addTableColumn(column)
        table.headerView = nil
        table.style = .plain
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        let scroll = NSScrollView(frame: content.bounds)
        scroll.hasVerticalScroller = true
        scroll.autoresizingMask = [.width, .height]
        scroll.documentView = table
        column.width = scroll.contentSize.width
        return scroll
    }
}

// ---- list ----------------------------------------------------------------------------------

/// A row: the title over the subtitle, 16 points in from the left.
final class RowCell: NSTableCellView {
    static let id = NSUserInterfaceItemIdentifier("RowCell")
    let title = NSTextField(labelWithString: "")
    let subtitle = NSTextField(labelWithString: "")

    init() {
        super.init(frame: NSRect(x: 0, y: 0, width: width, height: 51))
        identifier = RowCell.id
        title.font = .boldSystemFont(ofSize: 15)
        title.textColor = .labelColor
        subtitle.font = .systemFont(ofSize: 13)
        subtitle.textColor = .secondaryLabelColor
        title.frame = NSRect(x: 16, y: 26, width: width - 32, height: 19)
        subtitle.frame = NSRect(x: 16, y: 7, width: width - 32, height: 17)
        title.autoresizingMask = [.width]
        subtitle.autoresizingMask = [.width]
        addSubview(title)
        addSubview(subtitle)
    }

    required init?(coder: NSCoder) {
        fatalError("not from a nib")
    }
}

final class ListSource: NSObject, NSTableViewDataSource, NSTableViewDelegate {
    func numberOfRows(in tableView: NSTableView) -> Int {
        rowCount
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let cell = tableView.makeView(withIdentifier: RowCell.id, owner: self) as? RowCell ?? RowCell()
        cell.title.stringValue = "Row \(row)"
        cell.subtitle.stringValue = "Item number \(row) of \(rowCount)"
        return cell
    }

    func table() -> NSTableView {
        let table = NSTableView()
        table.rowHeight = 51
        table.intercellSpacing = NSSize(width: 0, height: 1)
        table.gridStyleMask = .solidHorizontalGridLineMask
        table.dataSource = self
        table.delegate = self
        return table
    }
}

final class ListScreen: Screen {
    let source = ListSource()

    init() {
        super.init(title: "10,000 rows")
        content.addSubview(scrolling(source.table()))
    }
}

final class ListOpenScreen: Screen {
    let source = ListSource()
    var label: NSTextField?

    init() {
        super.init(title: "10,000 rows")
        label = placeholder("The list opens in a second.")
    }

    override func handle(_ action: String, _ arg: Int) {
        if action == "open" {
            label?.removeFromSuperview()
            let scroll = scrolling(source.table())
            content.addSubview(scroll)
            content.layoutSubtreeIfNeeded()
        }
    }
}

// ---- chat ----------------------------------------------------------------------------------

/// A message: its bubble, at one side, the text over the time (and the ticks of one sent).
final class BubbleCell: NSTableCellView {
    static let id = NSUserInterfaceItemIdentifier("Bubble")
    let bubble = NSView()
    let text = NSTextField(wrappingLabelWithString: "")
    let meta = NSTextField(labelWithString: "")
    private var toLeft: [NSLayoutConstraint] = []
    private var toRight: [NSLayoutConstraint] = []

    init() {
        super.init(frame: .zero)
        identifier = BubbleCell.id
        bubble.wantsLayer = true
        bubble.layer?.cornerRadius = 8
        text.font = .systemFont(ofSize: 15)
        text.textColor = .black
        text.preferredMaxLayoutWidth = width - 60 - 8 - 16
        meta.font = .systemFont(ofSize: 11)
        meta.alignment = .right
        for v in [bubble, text, meta] {
            v.translatesAutoresizingMaskIntoConstraints = false
        }
        addSubview(bubble)
        bubble.addSubview(text)
        bubble.addSubview(meta)
        toLeft = [bubble.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 8),
                  bubble.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -60)]
        toRight = [bubble.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
                   bubble.leadingAnchor.constraint(greaterThanOrEqualTo: leadingAnchor, constant: 60)]
        NSLayoutConstraint.activate([
            bubble.topAnchor.constraint(equalTo: topAnchor, constant: 2),
            bubble.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -2),
            text.topAnchor.constraint(equalTo: bubble.topAnchor, constant: 6),
            text.leadingAnchor.constraint(equalTo: bubble.leadingAnchor, constant: 8),
            text.trailingAnchor.constraint(equalTo: bubble.trailingAnchor, constant: -8),
            meta.topAnchor.constraint(equalTo: text.bottomAnchor, constant: 2),
            meta.leadingAnchor.constraint(greaterThanOrEqualTo: bubble.leadingAnchor, constant: 8),
            meta.trailingAnchor.constraint(equalTo: bubble.trailingAnchor, constant: -8),
            meta.bottomAnchor.constraint(equalTo: bubble.bottomAnchor, constant: -6),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("not from a nib")
    }

    func show(_ m: Message) {
        text.stringValue = m.text
        let line = NSMutableAttributedString(string: m.time, attributes: [.foregroundColor: color(ChatColor.meta), .font: NSFont.systemFont(ofSize: 11)])
        if m.sent {
            line.append(NSAttributedString(string: " ✓✓", attributes: [.foregroundColor: color(ChatColor.ticks), .font: NSFont.systemFont(ofSize: 11)]))
        }
        meta.attributedStringValue = line
        bubble.layer?.backgroundColor = color(m.sent ? ChatColor.sent : ChatColor.received).cgColor
        NSLayoutConstraint.deactivate(m.sent ? toLeft : toRight)
        NSLayoutConstraint.activate(m.sent ? toRight : toLeft)
    }
}

final class ChatScreen: Screen, NSTableViewDataSource, NSTableViewDelegate {
    override var barHeight: CGFloat { 56 }
    var all: [Message] = []
    var messages: [Message] = []
    let table = NSTableView()

    init() {
        super.init(title: "")
        all = chatMessages()
        messages = all
        content.frame.size.height -= 52
        table.usesAutomaticRowHeights = true
        table.intercellSpacing = .zero
        table.backgroundColor = color(ChatColor.background)
        table.selectionHighlightStyle = .none
        table.dataSource = self
        table.delegate = self
        let scroll = scrolling(table)
        scroll.drawsBackground = true
        scroll.backgroundColor = color(ChatColor.background)
        content.addSubview(scroll)
        let input = inputBar()
        input.frame = NSRect(x: 0, y: height - 52, width: width, height: 52)
        root.addSubview(input)
        table.scrollRowToVisible(messages.count - 1)
    }

    override func header(_ title: String) -> NSView {
        let bar = Flipped()
        bar.wantsLayer = true
        bar.layer?.backgroundColor = color(ChatColor.header).cgColor
        let avatar = NSView(frame: NSRect(x: 12, y: 10, width: 36, height: 36))
        avatar.wantsLayer = true
        avatar.layer?.backgroundColor = color(ChatColor.avatar).cgColor
        avatar.layer?.cornerRadius = 18
        let initial = NSTextField(labelWithString: "A")
        initial.font = .boldSystemFont(ofSize: 16)
        initial.textColor = color(ChatColor.header)
        initial.sizeToFit()
        initial.frame.origin = NSPoint(x: (36 - initial.frame.width) / 2, y: (36 - initial.frame.height) / 2)
        avatar.addSubview(initial)
        let name = NSTextField(labelWithString: "Alice")
        name.font = .boldSystemFont(ofSize: 16)
        name.textColor = .white
        name.frame = NSRect(x: 58, y: 8, width: 200, height: 20)
        let status = NSTextField(labelWithString: "online")
        status.font = .systemFont(ofSize: 12)
        status.textColor = .white
        status.frame = NSRect(x: 58, y: 29, width: 200, height: 16)
        for v in [avatar, name, status] {
            bar.addSubview(v)
        }
        return bar
    }

    func inputBar() -> NSView {
        let bar = Flipped()
        bar.wantsLayer = true
        bar.layer?.backgroundColor = color(ChatColor.inputBar).cgColor
        let field = NSTextField(labelWithString: "Message")
        field.font = .systemFont(ofSize: 15)
        field.textColor = .gray
        let pill = NSView(frame: NSRect(x: 8, y: 8, width: width - 60, height: 36))
        pill.wantsLayer = true
        pill.layer?.backgroundColor = NSColor.white.cgColor
        pill.layer?.cornerRadius = 18
        field.frame = NSRect(x: 14, y: 9, width: 200, height: 18)
        pill.addSubview(field)
        let send = NSView(frame: NSRect(x: width - 44, y: 8, width: 36, height: 36))
        send.wantsLayer = true
        send.layer?.backgroundColor = color(ChatColor.send).cgColor
        send.layer?.cornerRadius = 18
        bar.addSubview(pill)
        bar.addSubview(send)
        return bar
    }

    override func handle(_ action: String, _ arg: Int) {
        if action == "append" {
            messages.append(replayMessage(arg, from: all))
            table.insertRows(at: IndexSet(integer: messages.count - 1))
            table.scrollRowToVisible(messages.count - 1)
        }
    }

    func numberOfRows(in tableView: NSTableView) -> Int {
        messages.count
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let cell = tableView.makeView(withIdentifier: BubbleCell.id, owner: self) as? BubbleCell ?? BubbleCell()
        cell.show(messages[row])
        return cell
    }
}

// ---- grid ----------------------------------------------------------------------------------

/// A row of the grid: five cells, each a coloured square over its label.
final class GridRow: NSTableCellView {
    static let id = NSUserInterfaceItemIdentifier("GridRow")
    var squares: [NSView] = []
    var labels: [NSTextField] = []

    init() {
        super.init(frame: NSRect(x: 0, y: 0, width: width, height: 72))
        identifier = GridRow.id
        let w = (width - 16 - 8 * CGFloat(gridColumns - 1)) / CGFloat(gridColumns)
        for c in 0..<gridColumns {
            let x = 8 + CGFloat(c) * (w + 8)
            let square = NSView(frame: NSRect(x: x + (w - 40) / 2, y: 26, width: 40, height: 40))
            square.wantsLayer = true
            square.layer?.cornerRadius = 6
            let label = NSTextField(labelWithString: "")
            label.font = .systemFont(ofSize: 12)
            label.textColor = .black
            label.alignment = .center
            label.frame = NSRect(x: x, y: 6, width: w, height: 16)
            addSubview(square)
            addSubview(label)
            squares.append(square)
            labels.append(label)
        }
    }

    required init?(coder: NSCoder) {
        fatalError("not from a nib")
    }
}

final class GridScreen: Screen, NSTableViewDataSource, NSTableViewDelegate {
    var cells: [Cell] = []
    let table = NSTableView()

    init() {
        super.init(title: "Grid")
        table.rowHeight = 72
        table.intercellSpacing = .zero
        table.dataSource = self
        table.delegate = self
        table.selectionHighlightStyle = .none
        content.addSubview(scrolling(table))
    }

    override func handle(_ action: String, _ arg: Int) {
        switch action {
        case "grid": cells = gridCells()
        case "restyle": cells = restyled(cells)
        case "insert": cells = inserted(cells)
        default: return
        }
        table.reloadData()
        table.layoutSubtreeIfNeeded()
    }

    func numberOfRows(in tableView: NSTableView) -> Int {
        (cells.count + gridColumns - 1) / gridColumns
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let cell = tableView.makeView(withIdentifier: GridRow.id, owner: self) as? GridRow ?? GridRow()
        for c in 0..<gridColumns {
            let i = row * gridColumns + c
            let shown = i < cells.count
            cell.squares[c].isHidden = !shown
            cell.labels[c].isHidden = !shown
            if shown {
                cell.squares[c].layer?.backgroundColor = NSColor(hue: cells[i].hue / 360, saturation: 0.6, brightness: 0.9, alpha: 1).cgColor
                cell.labels[c].stringValue = cells[i].label
            }
        }
        return cell
    }
}

// ---- doc -----------------------------------------------------------------------------------

final class DocScreen: Screen {
    var prepared = ""
    var label: NSTextField?

    init() {
        super.init(title: "Document")
        label = placeholder("The document opens in a second.")
    }

    override func handle(_ action: String, _ arg: Int) {
        if action == "doc_prepare" {
            prepared = documentText()
        } else if action == "doc" {
            label?.removeFromSuperview()
            let scroll = NSTextView.scrollableTextView()
            scroll.frame = content.bounds
            scroll.autoresizingMask = [.width, .height]
            if let text = scroll.documentView as? NSTextView {
                text.font = .monospacedSystemFont(ofSize: 13, weight: .regular)
                text.string = prepared
            }
            content.addSubview(scroll)
            content.layoutSubtreeIfNeeded()
        }
    }
}

// ---- balls ---------------------------------------------------------------------------------

/// One view drawing every ball with Core Graphics at each refresh (its display link).
final class BallsView: Flipped {
    let field = BallField()
    var count = 0
    private var link: CADisplayLink?
    private static let colors: [CGColor] = (0..<360).map {
        NSColor(hue: CGFloat($0) / 360, saturation: 0.7, brightness: 0.9, alpha: 1).cgColor
    }

    override var isOpaque: Bool { true }

    func start() {
        let link = displayLink(target: self, selector: #selector(tick(_:)))
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    @objc func tick(_ link: CADisplayLink) {
        field.resize(count, width: bounds.width, height: bounds.height)
        field.step(now: link.targetTimestamp, width: bounds.width, height: bounds.height)
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let gc = NSGraphicsContext.current?.cgContext else { return }
        gc.setFillColor(NSColor.white.cgColor)
        gc.fill(bounds)
        for b in field.balls {
            gc.setFillColor(BallsView.colors[Int(b.hue) % 360])
            gc.fillEllipse(in: CGRect(x: b.x - b.r, y: b.y - b.r, width: b.r * 2, height: b.r * 2))
        }
    }
}

final class BallsScreen: Screen {
    let balls = BallsView()

    init() {
        super.init(title: "Balls")
        fill(balls)
        balls.start()
    }

    override func handle(_ action: String, _ arg: Int) {
        if action == "balls" {
            balls.count = arg
        }
    }
}
