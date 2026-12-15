// The benchmark's apps in UIKit, every mode (BENCH_MODE: list, list_open, chat, chat_replay,
// grid, doc, balls; ../../../README.md, "The apps"), filling the screen inside its safe area.
// The probe (../../../probe) times the first frame and runs the mode's script; this app does
// what it asks. iOS only (project.yml).
import UIKit
#if canImport(Bench)
import Bench
#endif
#if canImport(BenchProbe)
import BenchProbe
#endif

let rowCount = 10_000

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication,
                     didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        true
    }

    func application(_ application: UIApplication, configurationForConnecting session: UISceneSession,
                     options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let config = UISceneConfiguration(name: "Default", sessionRole: session.role)
        config.delegateClass = SceneDelegate.self
        return config
    }
}

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession,
               options connectionOptions: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else {
            return
        }
        let window = UIWindow(windowScene: scene)
        let controller: BenchController
        switch Probe.mode {
        case "list_open": controller = ListOpenController()
        case "chat", "chat_replay": controller = ChatController()
        case "grid": controller = GridController()
        case "doc": controller = DocController()
        case "balls": controller = BallsController()
        default: controller = ListController()
        }
        window.rootViewController = controller
        window.makeKeyAndVisible()
        self.window = window
    }
}

func color(_ hex: Int) -> UIColor {
    let (r, g, b) = rgb(hex)
    return UIColor(red: r, green: g, blue: b, alpha: 1)
}

/// A screen: a header bar over the mode's content, which the probe's actions change.
class BenchController: UIViewController {
    let content = UIView()
    var title_: String { "10,000 rows" }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .white
        let bar = header()
        view.addSubview(bar)
        view.addSubview(content)
        for v in [bar, content] {
            v.translatesAutoresizingMaskIntoConstraints = false
        }
        NSLayoutConstraint.activate([
            bar.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            bar.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            bar.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            content.topAnchor.constraint(equalTo: bar.bottomAnchor),
            content.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            content.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            content.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        build()
    }

    /// The header bar: 44 points, light gray, the title in bold.
    func header() -> UIView {
        let bar = UIView()
        bar.backgroundColor = UIColor(white: 0.93, alpha: 1)
        let label = UILabel()
        label.text = title_
        label.font = .boldSystemFont(ofSize: 16)
        label.textColor = .black
        label.translatesAutoresizingMaskIntoConstraints = false
        bar.addSubview(label)
        NSLayoutConstraint.activate([
            bar.heightAnchor.constraint(equalToConstant: 44),
            label.leadingAnchor.constraint(equalTo: bar.leadingAnchor, constant: 16),
            label.centerYAnchor.constraint(equalTo: bar.centerYAnchor),
        ])
        return bar
    }

    func build() {}

    func handle(_ action: String, _ arg: Int) {}

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        Probe.install { [weak self] action, arg in self?.handle(action, arg) }
        Probe.ready()
    }

    /// `child` fills the content area.
    func fill(_ child: UIView) {
        child.translatesAutoresizingMaskIntoConstraints = false
        content.addSubview(child)
        NSLayoutConstraint.activate([
            child.topAnchor.constraint(equalTo: content.topAnchor),
            child.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            child.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            child.bottomAnchor.constraint(equalTo: content.bottomAnchor),
        ])
    }

    /// The gray line an empty first screen shows.
    func placeholder(_ text: String) -> UILabel {
        let label = UILabel()
        label.text = text
        label.font = .systemFont(ofSize: 15)
        label.textColor = .secondaryLabel
        label.textAlignment = .center
        fill(label)
        return label
    }
}

// ---- list ----------------------------------------------------------------------------------

final class ListSource: NSObject, UITableViewDataSource {
    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        rowCount
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "row", for: indexPath)
        var content = UIListContentConfiguration.subtitleCell()
        content.text = "Row \(indexPath.row)"
        content.textProperties.font = .boldSystemFont(ofSize: 15)
        content.secondaryText = "Item number \(indexPath.row) of \(rowCount)"
        content.secondaryTextProperties.font = .systemFont(ofSize: 13)
        content.secondaryTextProperties.color = .secondaryLabel
        cell.contentConfiguration = content
        return cell
    }

    func table() -> UITableView {
        let table = UITableView(frame: .zero, style: .plain)
        table.rowHeight = 52
        table.register(UITableViewCell.self, forCellReuseIdentifier: "row")
        table.dataSource = self
        return table
    }
}

final class ListController: BenchController {
    let source = ListSource()

    override func build() {
        fill(source.table())
    }
}

final class ListOpenController: BenchController {
    let source = ListSource()
    var label: UILabel?

    override func build() {
        label = placeholder("The list opens in a second.")
    }

    override func handle(_ action: String, _ arg: Int) {
        if action == "open" {
            label?.removeFromSuperview()
            let table = source.table()
            fill(table)
            content.layoutIfNeeded()
        }
    }
}

// ---- chat ----------------------------------------------------------------------------------

final class BubbleCell: UITableViewCell {
    static let id = "bubble"
    let bubble = UIView()
    let text = UILabel()
    let meta = UILabel()
    private var leading: NSLayoutConstraint!
    private var trailing: NSLayoutConstraint!
    private var leadingMin: NSLayoutConstraint!
    private var trailingMin: NSLayoutConstraint!

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        backgroundColor = .clear
        selectionStyle = .none
        bubble.layer.cornerRadius = 8
        text.numberOfLines = 0
        text.font = .systemFont(ofSize: 15)
        text.textColor = .black
        meta.font = .systemFont(ofSize: 11)
        meta.textAlignment = .right
        for v in [bubble, text, meta] {
            v.translatesAutoresizingMaskIntoConstraints = false
        }
        contentView.addSubview(bubble)
        bubble.addSubview(text)
        bubble.addSubview(meta)
        leading = bubble.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 8)
        trailing = bubble.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -8)
        leadingMin = bubble.leadingAnchor.constraint(greaterThanOrEqualTo: contentView.leadingAnchor, constant: 60)
        trailingMin = bubble.trailingAnchor.constraint(lessThanOrEqualTo: contentView.trailingAnchor, constant: -60)
        NSLayoutConstraint.activate([
            bubble.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 2),
            bubble.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -2),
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
        text.text = m.text
        let line = NSMutableAttributedString(string: m.time, attributes: [.foregroundColor: color(ChatColor.meta)])
        if m.sent {
            line.append(NSAttributedString(string: " ✓✓", attributes: [.foregroundColor: color(ChatColor.ticks)]))
        }
        meta.attributedText = line
        bubble.backgroundColor = color(m.sent ? ChatColor.sent : ChatColor.received)
        leading.isActive = !m.sent
        leadingMin.isActive = m.sent
        trailing.isActive = m.sent
        trailingMin.isActive = !m.sent
    }
}

final class ChatController: BenchController, UITableViewDataSource {
    var all: [Message] = []
    var messages: [Message] = []
    let table = UITableView(frame: .zero, style: .plain)

    override func header() -> UIView {
        let bar = UIView()
        bar.backgroundColor = color(ChatColor.header)
        let avatar = UILabel()
        avatar.text = "A"
        avatar.textAlignment = .center
        avatar.font = .boldSystemFont(ofSize: 16)
        avatar.textColor = color(ChatColor.header)
        avatar.backgroundColor = color(ChatColor.avatar)
        avatar.layer.cornerRadius = 18
        avatar.layer.masksToBounds = true
        let name = UILabel()
        name.text = "Alice"
        name.font = .boldSystemFont(ofSize: 16)
        name.textColor = .white
        let status = UILabel()
        status.text = "online"
        status.font = .systemFont(ofSize: 12)
        status.textColor = .white
        for v in [avatar, name, status] {
            v.translatesAutoresizingMaskIntoConstraints = false
            bar.addSubview(v)
        }
        NSLayoutConstraint.activate([
            bar.heightAnchor.constraint(equalToConstant: 56),
            avatar.leadingAnchor.constraint(equalTo: bar.leadingAnchor, constant: 12),
            avatar.centerYAnchor.constraint(equalTo: bar.centerYAnchor),
            avatar.widthAnchor.constraint(equalToConstant: 36),
            avatar.heightAnchor.constraint(equalToConstant: 36),
            name.leadingAnchor.constraint(equalTo: avatar.trailingAnchor, constant: 10),
            name.bottomAnchor.constraint(equalTo: bar.centerYAnchor),
            status.leadingAnchor.constraint(equalTo: name.leadingAnchor),
            status.topAnchor.constraint(equalTo: bar.centerYAnchor, constant: 1),
        ])
        return bar
    }

    override func build() {
        all = chatMessages()
        messages = all
        table.backgroundColor = color(ChatColor.background)
        table.separatorStyle = .none
        table.rowHeight = UITableView.automaticDimension
        table.estimatedRowHeight = 60
        table.register(BubbleCell.self, forCellReuseIdentifier: BubbleCell.id)
        table.dataSource = self
        table.contentInset = UIEdgeInsets(top: 6, left: 0, bottom: 6, right: 0)
        let input = inputBar()
        for v in [table, input] {
            v.translatesAutoresizingMaskIntoConstraints = false
            content.addSubview(v)
        }
        NSLayoutConstraint.activate([
            table.topAnchor.constraint(equalTo: content.topAnchor),
            table.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            table.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            input.topAnchor.constraint(equalTo: table.bottomAnchor),
            input.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            input.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            input.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor),
            input.heightAnchor.constraint(equalToConstant: 52),
        ])
    }

    func inputBar() -> UIView {
        let bar = UIView()
        bar.backgroundColor = color(ChatColor.inputBar)
        let field = UILabel()
        field.text = "   Message"
        field.font = .systemFont(ofSize: 15)
        field.textColor = .gray
        field.backgroundColor = .white
        field.layer.cornerRadius = 18
        field.layer.masksToBounds = true
        let send = UIView()
        send.backgroundColor = color(ChatColor.send)
        send.layer.cornerRadius = 18
        for v in [field, send] {
            v.translatesAutoresizingMaskIntoConstraints = false
            bar.addSubview(v)
        }
        NSLayoutConstraint.activate([
            field.leadingAnchor.constraint(equalTo: bar.leadingAnchor, constant: 8),
            field.centerYAnchor.constraint(equalTo: bar.centerYAnchor),
            field.heightAnchor.constraint(equalToConstant: 36),
            send.leadingAnchor.constraint(equalTo: field.trailingAnchor, constant: 8),
            send.trailingAnchor.constraint(equalTo: bar.trailingAnchor, constant: -8),
            send.centerYAnchor.constraint(equalTo: bar.centerYAnchor),
            send.widthAnchor.constraint(equalToConstant: 36),
            send.heightAnchor.constraint(equalToConstant: 36),
        ])
        return bar
    }

    override func viewWillAppear(_ animated: Bool) {
        table.layoutIfNeeded()
        scrollToEnd()
        super.viewWillAppear(animated)
    }

    func scrollToEnd() {
        if !messages.isEmpty {
            table.scrollToRow(at: IndexPath(row: messages.count - 1, section: 0), at: .bottom, animated: false)
        }
    }

    override func handle(_ action: String, _ arg: Int) {
        if action == "append" {
            messages.append(replayMessage(arg, from: all))
            table.insertRows(at: [IndexPath(row: messages.count - 1, section: 0)], with: .none)
            scrollToEnd()
        }
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        messages.count
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: BubbleCell.id, for: indexPath) as! BubbleCell
        cell.show(messages[indexPath.row])
        return cell
    }
}

// ---- grid ----------------------------------------------------------------------------------

final class GridCell: UICollectionViewCell {
    static let id = "cell"
    let square = UIView()
    let label = UILabel()

    override init(frame: CGRect) {
        super.init(frame: frame)
        square.layer.cornerRadius = 6
        label.font = .systemFont(ofSize: 12)
        label.textColor = .black
        label.textAlignment = .center
        contentView.addSubview(square)
        contentView.addSubview(label)
    }

    required init?(coder: NSCoder) {
        fatalError("not from a nib")
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let w = contentView.bounds.width
        square.frame = CGRect(x: (w - 40) / 2, y: 2, width: 40, height: 40)
        label.frame = CGRect(x: 0, y: 46, width: w, height: 16)
    }
}

final class GridController: BenchController, UICollectionViewDataSource {
    override var title_: String { "Grid" }
    var cells: [Cell] = []
    var grid: UICollectionView!
    var label: UILabel?

    override func build() {
        let layout = UICollectionViewFlowLayout()
        layout.minimumInteritemSpacing = 8
        layout.minimumLineSpacing = 8
        layout.sectionInset = UIEdgeInsets(top: 8, left: 8, bottom: 8, right: 8)
        grid = UICollectionView(frame: .zero, collectionViewLayout: layout)
        grid.backgroundColor = .white
        grid.register(GridCell.self, forCellWithReuseIdentifier: GridCell.id)
        grid.dataSource = self
        fill(grid)
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let w = (content.bounds.width - 16 - 8 * CGFloat(gridColumns - 1)) / CGFloat(gridColumns)
        if let layout = grid.collectionViewLayout as? UICollectionViewFlowLayout, w > 0,
           layout.itemSize.width != floor(w) {
            layout.itemSize = CGSize(width: floor(w), height: 64)
        }
    }

    override func handle(_ action: String, _ arg: Int) {
        switch action {
        case "grid": cells = gridCells()
        case "restyle": cells = restyled(cells)
        case "insert": cells = inserted(cells)
        default: return
        }
        grid.reloadData()
        grid.layoutIfNeeded()
    }

    func collectionView(_ collectionView: UICollectionView, numberOfItemsInSection section: Int) -> Int {
        cells.count
    }

    func collectionView(_ collectionView: UICollectionView, cellForItemAt indexPath: IndexPath) -> UICollectionViewCell {
        let cell = collectionView.dequeueReusableCell(withReuseIdentifier: GridCell.id, for: indexPath) as! GridCell
        let c = cells[indexPath.item]
        cell.square.backgroundColor = UIColor(hue: c.hue / 360, saturation: 0.6, brightness: 0.9, alpha: 1)
        cell.label.text = c.label
        return cell
    }
}

// ---- doc -----------------------------------------------------------------------------------

final class DocController: BenchController {
    override var title_: String { "Document" }
    var prepared = ""
    var label: UILabel?

    override func build() {
        label = placeholder("The document opens in a second.")
    }

    override func handle(_ action: String, _ arg: Int) {
        if action == "doc_prepare" {
            prepared = documentText()
        } else if action == "doc" {
            label?.removeFromSuperview()
            let text = UITextView()
            text.font = .monospacedSystemFont(ofSize: 13, weight: .regular)
            text.text = prepared
            fill(text)
            content.layoutIfNeeded()
        }
    }
}

// ---- balls ---------------------------------------------------------------------------------

/// One view drawing every ball with Core Graphics at each refresh: UIKit's way to draw many
/// shapes that all move (a layer per ball is the other; see the README).
final class BallsView: UIView {
    let field = BallField()
    var count = 0
    private var link: CADisplayLink?
    private static let colors: [CGColor] = (0..<360).map {
        UIColor(hue: CGFloat($0) / 360, saturation: 0.7, brightness: 0.9, alpha: 1).cgColor
    }

    func start() {
        let link = CADisplayLink(target: self, selector: #selector(tick(_:)))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    @objc func tick(_ link: CADisplayLink) {
        field.resize(count, width: bounds.width, height: bounds.height)
        field.step(now: link.targetTimestamp, width: bounds.width, height: bounds.height)
        setNeedsDisplay()
    }

    override func draw(_ rect: CGRect) {
        guard let gc = UIGraphicsGetCurrentContext() else { return }
        gc.setFillColor(UIColor.white.cgColor)
        gc.fill(bounds)
        for b in field.balls {
            gc.setFillColor(BallsView.colors[Int(b.hue) % 360])
            gc.fillEllipse(in: CGRect(x: b.x - b.r, y: b.y - b.r, width: b.r * 2, height: b.r * 2))
        }
    }
}

final class BallsController: BenchController {
    override var title_: String { "Balls" }
    let balls = BallsView()

    override func build() {
        balls.backgroundColor = .white
        balls.isOpaque = true
        fill(balls)
        balls.start()
    }

    override func handle(_ action: String, _ arg: Int) {
        if action == "balls" {
            balls.count = arg
        }
    }
}
