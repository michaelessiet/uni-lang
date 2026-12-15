// The probe's command interface (../probe/bench_probe.h, bench_command) in Swift, for the
// iOS apps that can take Swift sources but not Objective-C ones: One (a PeachModule,
// ../one/native/BenchProbe/) and NitroUI (a Nitro HybridObject, ../nitroui/). The same
// measures as the Objective-C probe, on the same clocks:
//
//   - times since the process started: the kernel's p_starttime (sysctl KERN_PROC_PID);
//   - a frame is shown at the first display-link tick after the Core Animation commit of the
//     run-loop turn that made it (an observer at BeforeWaiting|Exit, ordered last);
//   - footprint: TASK_VM_INFO phys_footprint, in MiB;
//   - a scroll's frames: display-link ticks, as the Objective-C probe's meter;
//   - the scripted scrolls on the largest UIScrollView (flings, the chat's fixed speed).
//
// Commands, one a line (bench_probe.h): ready, trigger NAME, shown NAME, footprint NAME,
// meter_begin NAME, meter_end NAME, scroll list|chat, line KEY VALUE, hot LABEL, done.
// Written for Swift 5 and 6 language modes: everything runs on the main actor.
import Foundation
import QuartzCore
import UIKit
import os

public enum BenchProbe {
    /// One command; from any thread.
    public static func command(_ line: String) {
        if Thread.isMainThread {
            MainActor.assumeIsolated { BenchCore.shared.command(line) }
        } else {
            DispatchQueue.main.async {
                MainActor.assumeIsolated { BenchCore.shared.command(line) }
            }
        }
    }

    /// BENCH_MODE, else the argument after --bench-mode, else "list".
    public static func mode() -> String {
        if let m = ProcessInfo.processInfo.environment["BENCH_MODE"], !m.isEmpty {
            return m
        }
        let args = ProcessInfo.processInfo.arguments
        if let i = args.firstIndex(of: "--bench-mode"), i + 1 < args.count {
            return args[i + 1]
        }
        return "list"
    }

    public static func env(_ name: String, _ fallback: Double) -> Double {
        ProcessInfo.processInfo.environment[name].flatMap(Double.init) ?? fallback
    }

    /// The screen's width in points (portrait).
    public static func screenWidth() -> Double {
        if Thread.isMainThread {
            return MainActor.assumeIsolated { Double(UIScreen.main.bounds.width) }
        }
        return 390
    }

    // ---- Clocks and output (any thread) ----

    static let startWall: Double = {
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        var mib: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
        if sysctl(&mib, 4, &info, &size, nil, 0) == 0 {
            let tv = info.kp_proc.p_un.__p_starttime
            return Double(tv.tv_sec) + Double(tv.tv_usec) / 1e6
        }
        return wallNow()
    }()

    static func wallNow() -> Double {
        var tv = timeval()
        gettimeofday(&tv, nil)
        return Double(tv.tv_sec) + Double(tv.tv_usec) / 1e6
    }

    static func mediaToWall(_ media: Double) -> Double {
        wallNow() - (CACurrentMediaTime() - media)
    }

    static let logger = Logger(subsystem: "dev.uni.bench", category: "bench")

    static func out(_ text: String) {
        logger.log("\(text, privacy: .public)")
        FileHandle.standardOutput.write(Data(text.utf8))
    }

    static func text(_ key: String, _ value: String) {
        out("BENCH \(key)=\(value)\n")
    }

    static func line(_ key: String, _ value: Double) {
        if value == value.rounded(), abs(value) < 1e15 {
            text(key, String(format: "%.0f", value))
        } else {
            text(key, String(format: "%.3f", value))
        }
    }

    static func footprintMB() -> Double {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        // task_self_trap() is mach_task_self() as a function (the macro's variable is not
        // usable from Swift 6).
        let task = task_self_trap()
        let kr = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(task, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        return kr == KERN_SUCCESS ? Double(info.phys_footprint) / 1048576 : 0
    }

    static func cpuSeconds() -> Double {
        var u = rusage()
        getrusage(RUSAGE_SELF, &u)
        return Double(u.ru_utime.tv_sec) + Double(u.ru_utime.tv_usec) / 1e6
            + Double(u.ru_stime.tv_sec) + Double(u.ru_stime.tv_usec) / 1e6
    }
}

/// A display link calling `tick` with each refresh's timestamp (media time).
@MainActor final class BenchTicker: NSObject {
    private var link: CADisplayLink?
    private let tick: (Double) -> Void

    init(_ tick: @escaping (Double) -> Void) {
        self.tick = tick
        super.init()
        let link = CADisplayLink(target: self, selector: #selector(fire(_:)))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 80, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    @objc private func fire(_ link: CADisplayLink) {
        tick(link.timestamp)
    }

    func stop() {
        link?.invalidate()
        link = nil
    }
}

@MainActor final class BenchCore {
    static let shared = BenchCore()

    private var marked = Set<String>()
    private var triggers: [String: Double] = [:]
    private var hotLast: String?
    private var meterTimes: [Double] = []
    private var meterTicker: BenchTicker?
    private var meterCPU = 0.0
    private var meterWall = 0.0
    private var drive: Drive?

    func command(_ raw: String) {
        let line = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let w = line.split(separator: " ", omittingEmptySubsequences: true).map(String.init)
        guard let op = w.first else { return }
        let a1 = w.count > 1 ? w[1] : ""
        switch op {
        case "ready":
            shown("first_frame", hot: false)
        case "trigger":
            triggers[a1] = CACurrentMediaTime()
        case "shown":
            shown(a1, hot: false)
        case "footprint":
            BenchProbe.line("\(a1)_mb", BenchProbe.footprintMB())
        case "meter_begin":
            meterBegin()
        case "meter_end":
            meterEnd(a1)
        case "scroll":
            scroll(a1)
        case "line" where w.count > 2:
            BenchProbe.text(a1, w[2])
        case "hot":
            hot(String(line.dropFirst(min(4, line.count))))
        case "done":
            BenchProbe.text("done", "1")
        default:
            break
        }
    }

    // ---- First frame and changes ----

    private func shown(_ name: String, hot: Bool) {
        let trigger = triggers[name]
        let observer = CFRunLoopObserverCreateWithHandler(
            kCFAllocatorDefault,
            CFRunLoopActivity.beforeWaiting.rawValue | CFRunLoopActivity.exit.rawValue,
            false, CFIndex(Int32.max)
        ) { _, _ in
            MainActor.assumeIsolated {
                var ticker: BenchTicker?
                ticker = BenchTicker { timestamp in
                    ticker?.stop()
                    ticker = nil
                    let t = max(timestamp, CACurrentMediaTime())
                    BenchCore.shared.report(name, trigger: trigger, hot: hot, at: t)
                }
            }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
    }

    private func report(_ name: String, trigger: Double?, hot: Bool, at t: Double) {
        if hot {
            BenchProbe.text("hot_frame_ns", String(format: "%.0f", BenchProbe.mediaToWall(t) * 1e9))
            return
        }
        if let trigger {
            BenchProbe.line("\(name)_ms", (t - trigger) * 1000)
        } else if !marked.contains(name) {
            marked.insert(name)
            BenchProbe.line("\(name)_ms", (BenchProbe.mediaToWall(t) - BenchProbe.startWall) * 1000)
        }
    }

    private func hot(_ label: String) {
        guard let last = hotLast else {
            hotLast = label
            return
        }
        if last == label {
            return
        }
        hotLast = label
        BenchProbe.text("hot_build_ns", String(format: "%.0f", BenchProbe.wallNow() * 1e9))
        shown("hot", hot: true)
    }

    // ---- Frame meter ----

    private func meterBegin() {
        meterTimes = []
        meterCPU = BenchProbe.cpuSeconds()
        meterWall = CACurrentMediaTime()
        meterTicker?.stop()
        meterTicker = BenchTicker { t in BenchCore.shared.meterTimes.append(t) }
    }

    private func meterEnd(_ name: String) {
        meterTicker?.stop()
        meterTicker = nil
        let seconds = CACurrentMediaTime() - meterWall
        let cpu = BenchProbe.cpuSeconds() - meterCPU
        let t = meterTimes.sorted()
        var d: [Double] = []
        for i in 0..<max(0, t.count - 1) {
            d.append((t[i + 1] - t[i]) * 1000)
        }
        let over8 = d.filter { $0 > 8.4 }.count
        let over16 = d.filter { $0 > 16.8 }.count
        d.sort()
        let k = d.count
        let span = t.count > 1 ? t[t.count - 1] - t[0] : 0
        func at(_ q: Double) -> Double { k > 0 ? d[min(k - 1, Int(Double(k) * q))] : 0 }
        BenchProbe.line("\(name)_fps", span > 0 ? Double(k) / span : 0)
        BenchProbe.line("\(name)_frames", Double(t.count))
        BenchProbe.line("\(name)_seconds", seconds)
        BenchProbe.line("\(name)_p50_ms", k > 0 ? d[k / 2] : 0)
        BenchProbe.line("\(name)_p95_ms", at(0.95))
        BenchProbe.line("\(name)_p99_ms", at(0.99))
        BenchProbe.line("\(name)_max_ms", k > 0 ? d[k - 1] : 0)
        BenchProbe.line("\(name)_over8", Double(over8))
        BenchProbe.line("\(name)_over16", Double(over16))
        BenchProbe.line("\(name)_cpu_pct", seconds > 0 ? cpu / seconds * 100 : 0)
        BenchProbe.line("\(name)_hz", Double(UIScreen.main.maximumFramesPerSecond))
        BenchProbe.text("\(name)_method", "displaylink")
    }

    // ---- Scripted scrolls ----

    private struct Drive {
        var name: String
        var fling: Bool
        var v, seconds, gap, tau: Double
        var flings: Int
        var t0 = 0.0, last = 0.0, base = 0.0
        var given = -1
        var view: UIScrollView
        var ticker: BenchTicker?
    }

    private func findScroll() -> UIScrollView? {
        var todo: [UIView] = []
        for scene in UIApplication.shared.connectedScenes {
            if let s = scene as? UIWindowScene {
                todo.append(contentsOf: s.windows)
            }
        }
        var best: UIScrollView?
        var most = 0.0
        while let v = todo.popLast() {
            if let s = v as? UIScrollView, !(s is UITextView) {
                let room = Double(s.contentSize.height - s.bounds.height)
                if room > most {
                    most = room
                    best = s
                }
            }
            todo.append(contentsOf: v.subviews)
        }
        return best
    }

    /// The offset from the top (the other end for a list drawn upside down), and the most.
    private func offset(_ s: UIScrollView) -> (Double, Double) {
        let inset = s.adjustedContentInset
        let most = Double(s.contentSize.height + inset.bottom - s.bounds.height + inset.top)
        var y = Double(s.contentOffset.y + inset.top)
        if s.transform.d < 0 {
            y = most - y
        }
        return (y, most)
    }

    private func scrollTo(_ s: UIScrollView, _ target: Double) {
        let (_, most) = offset(s)
        var y = max(0, min(target, most))
        if s.transform.d < 0 {
            y = most - y
        }
        s.setContentOffset(CGPoint(x: s.contentOffset.x, y: y - Double(s.adjustedContentInset.top)), animated: false)
    }

    private func scroll(_ kind: String) {
        let fling = kind != "chat"
        let name = fling ? "list_scroll" : "chat_scroll"
        guard let view = findScroll() else {
            BenchProbe.text("error", "no scroll view to scroll")
            finish()
            return
        }
        drive = Drive(
            name: name, fling: fling,
            v: fling ? BenchProbe.env("BENCH_FLING_V", 24000) : BenchProbe.env("BENCH_CHAT_SPEED", 20000),
            seconds: BenchProbe.env("BENCH_CHAT_SECONDS", 20), gap: 1.5, tau: 0.325,
            flings: Int(BenchProbe.env("BENCH_FLINGS", 4)), view: view)
        meterBegin()
        drive?.ticker = BenchTicker { t in BenchCore.shared.driveTick(t) }
    }

    private func driveTick(_ timestamp: Double) {
        guard var d = drive else { return }
        let now = max(timestamp, CACurrentMediaTime())
        if d.t0 == 0 {
            d.t0 = now
            d.last = now
            d.base = offset(d.view).0
            drive = d
            return
        }
        let t = now - d.t0, dt = now - d.last
        d.last = now
        let y = offset(d.view).0
        var over = false
        var top = false
        if d.fling {
            let i = Int(t / d.gap)
            if i >= d.flings {
                over = true
            } else {
                if i != d.given {
                    d.given = i
                    d.base = y
                }
                let ti = t - Double(i) * d.gap
                let dir = i % 2 == 0 ? 1.0 : -1.0
                scrollTo(d.view, d.base + dir * d.v * d.tau * (1 - exp(-ti / d.tau)))
            }
        } else if t >= d.seconds || y <= 0 {
            top = y <= 0
            over = true
        } else {
            scrollTo(d.view, y - d.v * dt)
        }
        drive = d
        if !over {
            return
        }
        d.ticker?.stop()
        drive = nil
        meterEnd(d.name)
        BenchProbe.line("\(d.name)_reached_top", top ? 1 : 0)
        finish()
    }

    private func finish() {
        BenchProbe.line("footprint_scrolled_mb", BenchProbe.footprintMB())
        BenchProbe.text("done", "1")
    }
}
