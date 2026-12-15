// The benchmark's list in AppKit: a 400x700 window with a header and a view-based
// NSTableView of 10,000 rows (cells reused as it scrolls), each a bold "Row N" over a
// secondary "Item number N of 10000", 52 points apart with a grid line between them.
import AppKit
#if canImport(Bench)
import Bench
#endif

let rowCount = 10_000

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

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSTableViewDataSource, NSTableViewDelegate {
    private var window: NSWindow?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let width: CGFloat = 400, height: CGFloat = 700, bar: CGFloat = 44
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: height),
                              styleMask: [.titled, .closable, .miniaturizable],
                              backing: .buffered, defer: false)
        window.title = "List"
        window.isReleasedWhenClosed = false
        let content = NSView(frame: NSRect(x: 0, y: 0, width: width, height: height))

        // The header bar, at the top (AppKit's y grows upwards).
        let header = NSView(frame: NSRect(x: 0, y: height - bar, width: width, height: bar))
        header.wantsLayer = true
        header.layer?.backgroundColor = NSColor(white: 0.93, alpha: 1).cgColor
        header.autoresizingMask = [.width, .minYMargin]
        let label = NSTextField(labelWithString: "10,000 rows")
        label.font = .boldSystemFont(ofSize: 16)
        label.textColor = .black
        label.sizeToFit()
        label.frame.origin = NSPoint(x: 16, y: ((bar - label.frame.height) / 2).rounded())
        header.addSubview(label)
        content.addSubview(header)
        let line = NSBox(frame: NSRect(x: 0, y: height - bar - 1, width: width, height: 1))
        line.boxType = .separator
        line.autoresizingMask = [.width, .minYMargin]
        content.addSubview(line)

        let table = NSTableView()
        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("row"))
        column.resizingMask = .autoresizingMask
        table.addTableColumn(column)
        table.headerView = nil
        table.style = .plain
        table.rowHeight = 51
        table.intercellSpacing = NSSize(width: 0, height: 1)
        table.gridStyleMask = .solidHorizontalGridLineMask
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.dataSource = self
        table.delegate = self
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: width, height: height - bar - 1))
        scroll.hasVerticalScroller = true
        scroll.autoresizingMask = [.width, .height]
        scroll.documentView = table
        column.width = scroll.contentSize.width
        content.addSubview(scroll)

        window.contentView = content
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        self.window = window
        FirstFrame.mark()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    func numberOfRows(in tableView: NSTableView) -> Int {
        rowCount
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let cell = tableView.makeView(withIdentifier: RowCell.id, owner: self) as? RowCell ?? RowCell()
        cell.title.stringValue = "Row \(row)"
        cell.subtitle.stringValue = "Item number \(row) of \(rowCount)"
        return cell
    }
}

/// A row: the title over the subtitle, 16 points in from the left.
final class RowCell: NSTableCellView {
    static let id = NSUserInterfaceItemIdentifier("RowCell")
    let title = NSTextField(labelWithString: "")
    let subtitle = NSTextField(labelWithString: "")

    init() {
        super.init(frame: NSRect(x: 0, y: 0, width: 400, height: 51))
        identifier = RowCell.id
        title.font = .boldSystemFont(ofSize: 15)
        title.textColor = .labelColor
        subtitle.font = .systemFont(ofSize: 13)
        subtitle.textColor = .secondaryLabelColor
        title.frame = NSRect(x: 16, y: 26, width: 368, height: 19)
        subtitle.frame = NSRect(x: 16, y: 7, width: 368, height: 17)
        title.autoresizingMask = [.width]
        subtitle.autoresizingMask = [.width]
        addSubview(title)
        addSubview(subtitle)
    }

    required init?(coder: NSCoder) {
        fatalError("not from a nib")
    }
}
