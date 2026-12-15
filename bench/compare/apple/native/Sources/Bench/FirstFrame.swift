// The first-frame mark every native app of the benchmark gives, the same way: once the list is
// in the window, the line FIRST_FRAME on standard output.
//
// On iOS it is written at the first tick of a display link added when the list appears: the
// main thread gets to the tick only after it has laid out the list and committed the frame
// with its rows to the render server, which shows it at that refresh. On macOS, where the
// harness times every app by watching the window's pixels instead, it is written two turns of
// the main queue after the window is shown, and is only kept beside the pixels' time.
//
// SwiftPM builds this as the module Bench; the Xcode project (project.yml) compiles it into
// each app, so the apps import it only when there is such a module.
import Foundation
#if os(iOS)
import QuartzCore
#endif

@MainActor
public enum FirstFrame {
    private static var marked = false

    /// Call when the list has appeared; the line is written once.
    public static func mark() {
        if marked {
            return
        }
        marked = true
        #if os(iOS)
        let link = CADisplayLink(target: Ticker(), selector: #selector(Ticker.tick(_:)))
        link.add(to: .main, forMode: .common)
        #else
        DispatchQueue.main.async {
            DispatchQueue.main.async {
                FirstFrame.write()
            }
        }
        #endif
    }

    /// Writes the line straight to the file (no stdio buffer to flush).
    public nonisolated static func write() {
        FileHandle.standardOutput.write(Data("FIRST_FRAME\n".utf8))
    }
}

#if os(iOS)
/// The display link's target (which it holds until invalidated).
final class Ticker: NSObject {
    @objc func tick(_ link: CADisplayLink) {
        link.invalidate()
        FirstFrame.write()
    }
}
#endif
