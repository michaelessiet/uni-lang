// What every Swift app of the benchmark shows, made the same way as in the other toolkits
// (../../README.md, "The apps"): the seeded generator, the chat's 10,000 messages, the balls,
// the grid's colours and the 2.4 MB document; and the probe's glue (../../probe).
//
// SwiftPM builds this as the module Bench; the Xcode project (project.yml) compiles it into each
// iOS app, so the apps import it only when there is such a module.
import Foundation
#if canImport(BenchProbe)
import BenchProbe
#endif

// ---- The seeded generator: Park and Miller's, the same in Swift, Dart, TypeScript and Uni ----

public struct Rand {
    var seed: Int

    public init(_ seed: Int) {
        self.seed = seed
    }

    public mutating func next() -> Int {
        seed = seed * 48271 % 2147483647
        return seed
    }
}

// ---- The chat ------------------------------------------------------------------------------

public let chatCount = 10_000

public let chatWords = ["hey", "so", "I", "was", "thinking", "about", "the", "trip", "next", "week",
                        "do", "you", "want", "to", "grab", "lunch", "later", "sounds", "good", "what",
                        "time", "works", "for", "me", "it", "is", "fine", "see", "there", "maybe",
                        "tomorrow", "ok"]

public struct Message: Identifiable, Equatable {
    public let id: Int
    public let text: String
    public let sent: Bool
    public let time: String
}

/// The chat's messages, oldest first: for each, whether it was sent (a draw), how many words
/// (1 to 30, a draw) and each word (a draw each); the time is 08:00 plus a minute every four.
public func chatMessages() -> [Message] {
    var r = Rand(42)
    var out: [Message] = []
    out.reserveCapacity(chatCount)
    for i in 0..<chatCount {
        let sent = r.next() % 2 == 0
        let n = 1 + r.next() % 30
        var words: [String] = []
        for _ in 0..<n {
            words.append(chatWords[r.next() % chatWords.count])
        }
        let minutes = (480 + i / 4) % 1440
        out.append(Message(id: i, text: words.joined(separator: " "), sent: sent,
                           time: String(format: "%02d:%02d", minutes / 60, minutes % 60)))
    }
    return out
}

/// The `k`th message the replay appends: a copy of an earlier one, with a new id.
public func replayMessage(_ k: Int, from all: [Message]) -> Message {
    let m = all[(k * 7919) % chatCount]
    return Message(id: chatCount + k, text: m.text, sent: m.sent, time: m.time)
}

/// The chat's colours, as 0xRRGGBB.
public enum ChatColor {
    public static let header = 0x075E54
    public static let background = 0xECE5DD
    public static let sent = 0xDCF8C6
    public static let received = 0xFFFFFF
    public static let meta = 0x667781
    public static let ticks = 0x34B7F1
    public static let inputBar = 0xF0F0F0
    public static let send = 0x25D366
    public static let avatar = 0xDFE5E7
}

// ---- The balls -----------------------------------------------------------------------------

public struct Ball {
    public var x: Double, y: Double, vx: Double, vy: Double
    public let r: Double
    /// Its colour's hue, 0 to 360 (saturation 0.7, brightness 0.9).
    public let hue: Double
}

/// N balls in a box, each moved every frame, bouncing off its sides. The first N are the same
/// whatever N becomes: each is drawn from the generator in turn.
public final class BallField {
    public var balls: [Ball] = []
    private var r = Rand(7)
    private var last: Double = 0

    public init() {}

    /// Has `n` balls, in a box `width` by `height`.
    public func resize(_ n: Int, width: Double, height: Double) {
        while balls.count < n {
            let x = Double(r.next() % 10_000) / 10_000 * width
            let y = Double(r.next() % 10_000) / 10_000 * height
            let radius = Double(4 + r.next() % 9)
            let vx = Double(100 + r.next() % 300) * (r.next() % 2 == 0 ? 1 : -1)
            let vy = Double(100 + r.next() % 300) * (r.next() % 2 == 0 ? 1 : -1)
            let hue = Double(r.next() % 360)
            balls.append(Ball(x: x, y: y, vx: vx, vy: vy, r: radius, hue: hue))
        }
        if balls.count > n {
            balls.removeLast(balls.count - n)
        }
    }

    /// Moves every ball to the time `now` (seconds).
    public func step(now: Double, width: Double, height: Double) {
        let dt = last == 0 ? 0 : min(now - last, 0.1)
        last = now
        for i in balls.indices {
            var b = balls[i]
            b.x += b.vx * dt
            b.y += b.vy * dt
            if b.x < b.r { b.x = b.r; b.vx = abs(b.vx) }
            if b.x > width - b.r { b.x = width - b.r; b.vx = -abs(b.vx) }
            if b.y < b.r { b.y = b.r; b.vy = abs(b.vy) }
            if b.y > height - b.r { b.y = height - b.r; b.vy = -abs(b.vy) }
            balls[i] = b
        }
    }
}

// ---- The grid ------------------------------------------------------------------------------

public let gridCount = 1000
public let gridColumns = 5

public struct Cell: Identifiable, Equatable {
    public let id: Int
    public let label: String
    public var hue: Double
}

/// The grid's 1,000 cells: "Cell N", hue N × 37.
public func gridCells() -> [Cell] {
    (0..<gridCount).map { Cell(id: $0, label: "Cell \($0)", hue: Double(($0 * 37) % 360)) }
}

/// Every cell's colour changed: its hue turned half way round.
public func restyled(_ cells: [Cell]) -> [Cell] {
    cells.map { c in
        var c = c
        c.hue = (c.hue + 180).truncatingRemainder(dividingBy: 360)
        return c
    }
}

/// 100 cells added at the start: "New K", hue K × 37 + 90.
public func inserted(_ cells: [Cell]) -> [Cell] {
    (0..<100).map { Cell(id: -1 - $0, label: "New \($0)", hue: Double(($0 * 37 + 90) % 360)) } + cells
}

// ---- The document --------------------------------------------------------------------------

/// The 2.4 MB document: blocks of a comment and a small function, numbered, until it is at least
/// 2,400,000 bytes.
public func documentText() -> String {
    var s = ""
    s.reserveCapacity(2_500_000)
    var n = 0
    while s.utf8.count < 2_400_000 {
        s += "// line \(n): the quick brown fox jumps over the lazy dog\n"
        s += "fn item_\(n)(a: i64, b: i64): i64 {\n    return a * \(n % 97) + b - \(n % 13)\n}\n\n"
        n += 1
    }
    return s
}

// ---- The probe's glue ----------------------------------------------------------------------

public enum Probe {
    /// What the app does when the probe's script asks (bench_probe.h): "open", "grid", ...
    public static var handler: ((String, Int) -> Void)?

    public static var mode: String {
        String(cString: bench_mode())
    }

    /// Takes the probe's actions, on the main thread.
    public static func install(_ handle: @escaping (String, Int) -> Void) {
        handler = handle
        bench_set_action { name, arg in
            guard let name = name else { return }
            Probe.handler?(String(cString: name), Int(arg))
        }
    }

    /// The first screen's content is in this turn of the run loop.
    public static func ready() {
        bench_ready()
    }

    public static func env(_ name: String, _ fallback: Double) -> Double {
        bench_env(name, fallback)
    }
}

/// 0xRRGGBB as red, green and blue from 0 to 1.
public func rgb(_ hex: Int) -> (Double, Double, Double) {
    (Double((hex >> 16) & 255) / 255, Double((hex >> 8) & 255) / 255, Double(hex & 255) / 255)
}
