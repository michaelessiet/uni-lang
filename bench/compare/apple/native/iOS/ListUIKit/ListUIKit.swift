// The benchmark's list in UIKit: a header bar and a plain UITableView of 10,000 rows (cells
// reused as it scrolls), each a bold "Row N" over a secondary "Item number N of 10000", 52
// points tall, filling the screen inside its safe area. iOS only (project.yml).
import UIKit
#if canImport(Bench)
import Bench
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
        window.rootViewController = ListController()
        window.makeKeyAndVisible()
        self.window = window
    }
}

final class ListController: UIViewController, UITableViewDataSource {
    private let table = UITableView(frame: .zero, style: .plain)

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        let bar = UIView()
        bar.backgroundColor = UIColor(white: 0.93, alpha: 1)
        let header = UILabel()
        header.text = "10,000 rows"
        header.font = .boldSystemFont(ofSize: 16)
        header.textColor = .black
        bar.addSubview(header)
        view.addSubview(bar)
        view.addSubview(table)
        for v in [bar, header, table] {
            v.translatesAutoresizingMaskIntoConstraints = false
        }
        NSLayoutConstraint.activate([
            bar.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            bar.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            bar.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            bar.heightAnchor.constraint(equalToConstant: 44),
            header.leadingAnchor.constraint(equalTo: bar.leadingAnchor, constant: 16),
            header.centerYAnchor.constraint(equalTo: bar.centerYAnchor),
            table.topAnchor.constraint(equalTo: bar.bottomAnchor),
            table.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            table.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            table.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        table.rowHeight = 52
        table.register(UITableViewCell.self, forCellReuseIdentifier: "row")
        table.dataSource = self
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        FirstFrame.mark()
    }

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
}
