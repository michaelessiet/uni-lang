// bench/compare/apple/flutter's macOS window: copied over macos/Runner/MainFlutterWindow.swift by
// patch_runner.py, so that the window's content is 400x700 and titled "Bench", as in the other
// apps. Otherwise Flutter's template.
import Cocoa
import FlutterMacOS

class MainFlutterWindow: NSWindow {
  override func awakeFromNib() {
    let flutterViewController = FlutterViewController()
    self.contentViewController = flutterViewController
    self.title = "Bench"
    self.setContentSize(NSSize(width: 400, height: 700))
    self.center()

    RegisterGeneratedPlugins(registry: flutterViewController)

    super.awakeFromNib()
  }
}
