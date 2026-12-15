// bench/compare/flutter's macOS window: copied over macos/Runner/MainFlutterWindow.swift after
// `flutter create --platforms=macos,ios .` (see ../README.md), so that the window's content is
// 400x700 and titled "List", as in the other apps. Otherwise Flutter's template.
import Cocoa
import FlutterMacOS

class MainFlutterWindow: NSWindow {
  override func awakeFromNib() {
    let flutterViewController = FlutterViewController()
    self.contentViewController = flutterViewController
    self.title = "List"
    self.setContentSize(NSSize(width: 400, height: 700))
    self.center()

    RegisterGeneratedPlugins(registry: flutterViewController)

    super.awakeFromNib()
  }
}
