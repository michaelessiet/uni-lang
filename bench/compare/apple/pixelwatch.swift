// pixelwatch: watch a window on the Mac's screen until the list app's rows are drawn in it,
// then print when, and exit. The macOS counterpart of ../pixelwait.c, and how run_apple.py
// times every app's first frame: it reads the pixels the window server has for the window,
// so it does not depend on what each toolkit can tell about its own frames.
//
//   swiftc -O -o pixelwatch pixelwatch.swift
//   ./pixelwatch --check                    # exit 0 if this terminal may record the screen
//   ./pixelwatch --pid -                    # READY, then reads a pid on stdin and watches its window
//   ./pixelwatch --pid 1234 --probe         # what it sees in that window now (for tuning)
//   ./pixelwatch --owner Simulator --baseline   # the Simulator's device window
//
// On success it prints `SEEN <ns> <window number>`, where <ns> is the CLOCK_UPTIME_RAW time
// (Python: time.clock_gettime_ns(time.CLOCK_UPTIME_RAW)) at which the poll that saw the rows
// began; on timeout, `TIMEOUT`, and exits 1.
//
// The window is the largest on-screen window of normal level, at least 200x300 points,
// owned by the process (--pid) or by the application of that name (--owner). Each poll
// captures it at 1x (CGWindowListCreateImage, looked up at run time since the macOS 15 SDK
// marks it unavailable to Swift; it still works, with the Screen Recording permission) and
// looks at a region of it, by default the lower two thirds without the edges, where the
// list's rows are, below the title bar and the header. The rows are "there" when:
//   - one shade (16 levels of luma) covers at least half the region: the list's background,
//     light or dark;
//   - at least --min-text pixels differ from it by 90 levels or more: text;
//   - those pixels make at least --min-bands bands of rows with gaps between them: several
//     lines of text, not one label (a launch screen's) or the title bar;
//   - with --baseline, at least a quarter of the region differs from what the window showed
//     when pixelwatch started (the Simulator's home screen).
import CoreGraphics
import Foundation
import ImageIO

setvbuf(stdout, nil, _IOLBF, 0)

struct Options {
    var timeout = 60.0
    var pid: pid_t? = nil
    var pidFromStdin = false
    var owner: String? = nil
    var left = 0.05, right = 0.95, top = 0.30, bottom = 0.95
    var baseline = false
    var minText = 300
    var minBands = 4
    var intervalMs = 4.0
    var probe = false
    var check = false
    var save: String? = nil
}

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("pixelwatch: \(message)\n".utf8))
    exit(2)
}

func parse() -> Options {
    var o = Options()
    var args = Array(CommandLine.arguments.dropFirst())
    var regionGiven = false
    func value() -> String {
        if args.isEmpty { fail("a value is missing") }
        return args.removeFirst()
    }
    func number() -> Double {
        let v = value()
        guard let d = Double(v) else { fail("not a number: \(v)") }
        return d
    }
    while !args.isEmpty {
        let a = args.removeFirst()
        switch a {
        case "--timeout": o.timeout = number()
        case "--pid":
            let v = value()
            if v == "-" {
                o.pidFromStdin = true
            } else if let p = Int32(v) {
                o.pid = p
            } else {
                fail("not a pid: \(v)")
            }
        case "--owner": o.owner = value()
        case "--left": o.left = number(); regionGiven = true
        case "--right": o.right = number(); regionGiven = true
        case "--top": o.top = number(); regionGiven = true
        case "--bottom": o.bottom = number(); regionGiven = true
        case "--baseline": o.baseline = true
        case "--min-text": o.minText = Int(number())
        case "--min-bands": o.minBands = Int(number())
        case "--interval-ms": o.intervalMs = number()
        case "--probe": o.probe = true
        case "--check": o.check = true
        case "--save": o.save = value()
        default: fail("unknown argument \(a)")
        }
    }
    // The Simulator's window: the device's screen is inside its bezel, below a toolbar.
    if o.owner != nil && !regionGiven {
        o.left = 0.15; o.right = 0.85; o.top = 0.40; o.bottom = 0.85
    }
    return o
}

func uptimeNs() -> UInt64 {
    clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
}

// CGWindowListCreateImage(CGRect, CGWindowListOption, CGWindowID, CGWindowImageOption)
typealias CreateImage = @convention(c) (CGRect, UInt32, UInt32, UInt32) -> Unmanaged<CGImage>?

let createImage: CreateImage = {
    // RTLD_DEFAULT is (void *)-2 on Darwin.
    guard let sym = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGWindowListCreateImage") else {
        fail("CGWindowListCreateImage is not in this macOS")
    }
    return unsafeBitCast(sym, to: CreateImage.self)
}()

/// The window to watch: (number, bounds), or nil while there is none.
func findWindow(_ o: Options, pid: pid_t?) -> (CGWindowID, CGRect)? {
    let opts: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
    guard let list = CGWindowListCopyWindowInfo(opts, kCGNullWindowID) as? [[String: Any]] else {
        return nil
    }
    var best: (CGWindowID, CGRect)? = nil
    for w in list {
        guard (w[kCGWindowLayer as String] as? Int) == 0,
              let number = w[kCGWindowNumber as String] as? Int,
              let dict = w[kCGWindowBounds as String] as? NSDictionary,
              let rect = CGRect(dictionaryRepresentation: dict as CFDictionary)
        else { continue }
        if let pid, (w[kCGWindowOwnerPID as String] as? Int) != Int(pid) { continue }
        if let owner = o.owner, (w[kCGWindowOwnerName as String] as? String) != owner { continue }
        if rect.width < 200 || rect.height < 300 { continue }
        if best == nil || rect.width * rect.height > best!.1.width * best!.1.height {
            best = (CGWindowID(number), rect)
        }
    }
    return best
}

func capture(_ id: CGWindowID) -> CGImage? {
    // kCGWindowListOptionIncludingWindow; kCGWindowImageBoundsIgnoreFraming | kCGWindowImageNominalResolution
    createImage(.null, 1 << 3, id, (1 << 0) | (1 << 4))?.takeRetainedValue()
}

/// The image's luma, a byte a pixel, rows from the top.
struct Luma {
    let width: Int, height: Int
    var pixels: [UInt8]
}

func luma(_ image: CGImage) -> Luma? {
    let w = image.width, h = image.height
    if w == 0 || h == 0 { return nil }
    var rgba = [UInt8](repeating: 0, count: w * h * 4)
    let drawn = rgba.withUnsafeMutableBytes { raw -> Bool in
        guard let ctx = CGContext(data: raw.baseAddress, width: w, height: h, bitsPerComponent: 8,
                                  bytesPerRow: w * 4, space: CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return false }
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
        return true
    }
    if !drawn { return nil }
    var out = [UInt8](repeating: 0, count: w * h)
    for i in 0..<(w * h) {
        let r = Int(rgba[i * 4]), g = Int(rgba[i * 4 + 1]), b = Int(rgba[i * 4 + 2])
        out[i] = UInt8((r * 54 + g * 183 + b * 19) >> 8)
    }
    return Luma(width: w, height: h, pixels: out)
}

struct Seen {
    var background = 0, share = 0.0, text = 0, bands = 0, changed = 0.0
    var ok = false
    var description: String {
        "background luma \(background) covering \(Int(share * 100))%, \(text) text pixels in \(bands) bands"
            + ", \(Int(changed * 100))% changed from the baseline"
    }
}

func look(_ l: Luma, _ o: Options, baseline: Luma?) -> Seen {
    var s = Seen()
    let x0 = Int(Double(l.width) * o.left), x1 = Int(Double(l.width) * o.right)
    let y0 = Int(Double(l.height) * o.top), y1 = Int(Double(l.height) * o.bottom)
    if x1 <= x0 || y1 <= y0 { return s }
    let total = (x1 - x0) * (y1 - y0)
    var hist = [Int](repeating: 0, count: 16)
    for y in y0..<y1 {
        for x in x0..<x1 { hist[Int(l.pixels[y * l.width + x]) >> 4] += 1 }
    }
    var bucket = 0
    for i in 1..<16 where hist[i] > hist[bucket] { bucket = i }
    s.share = Double(hist[bucket]) / Double(total)
    // The background's luma: the mean of its bucket.
    var sum = 0
    for y in y0..<y1 {
        for x in x0..<x1 {
            let v = Int(l.pixels[y * l.width + x])
            if v >> 4 == bucket { sum += v }
        }
    }
    let bg = hist[bucket] > 0 ? sum / hist[bucket] : bucket * 16 + 8
    s.background = bg
    var changed = 0
    let compare = baseline.flatMap { $0.width == l.width && $0.height == l.height ? $0 : nil }
    var lastTextRow = -100
    for y in y0..<y1 {
        var rowText = 0
        for x in x0..<x1 {
            let v = Int(l.pixels[y * l.width + x])
            if abs(v - bg) >= 90 { rowText += 1 }
            if let b = compare, abs(v - Int(b.pixels[y * l.width + x])) > 40 { changed += 1 }
        }
        if rowText > 0 {
            if y - lastTextRow > 3 { s.bands += 1 }
            lastTextRow = y
        }
        s.text += rowText
    }
    s.changed = Double(changed) / Double(total)
    s.ok = s.share >= 0.5 && s.text >= o.minText && s.bands >= o.minBands
    if o.baseline && baseline != nil {
        s.ok = s.ok && s.changed >= 0.25
    }
    return s
}

func savePNG(_ image: CGImage, _ path: String) {
    let url = URL(fileURLWithPath: path) as CFURL
    guard let dest = CGImageDestinationCreateWithURL(url, "public.png" as CFString, 1, nil) else { return }
    CGImageDestinationAddImage(dest, image, nil)
    _ = CGImageDestinationFinalize(dest)
}

let o = parse()
if o.check {
    if CGPreflightScreenCaptureAccess() {
        print("screen recording: allowed")
        exit(0)
    }
    _ = CGRequestScreenCaptureAccess()
    print("screen recording: not allowed. Allow this terminal in System Settings > Privacy & Security > "
        + "Screen & System Audio Recording, then quit and reopen the terminal.")
    exit(3)
}
if o.pid == nil && !o.pidFromStdin && o.owner == nil {
    fail("give --pid PID, --pid - or --owner NAME")
}

var base: Luma? = nil
if o.baseline {
    guard let w = findWindow(o, pid: o.pid), let image = capture(w.0), let l = luma(image) else {
        fail("no window to take a baseline of")
    }
    base = l
}

if o.probe {
    guard let w = findWindow(o, pid: o.pid) else { fail("no window") }
    let (id, rect) = w
    guard let image = capture(id), let l = luma(image) else { fail("cannot capture window \(id)") }
    if let path = o.save { savePNG(image, path) }
    let s = look(l, o, baseline: base)
    print("window \(id) at \(rect), \(l.width)x\(l.height) captured: \(s.description): \(s.ok ? "rows seen" : "no rows")")
    exit(s.ok ? 0 : 1)
}

print("READY")
var pid = o.pid
if o.pidFromStdin {
    guard let line = readLine(), let p = Int32(line.trimmingCharacters(in: .whitespaces)) else {
        fail("no pid on stdin")
    }
    pid = p
}
let start = uptimeNs()
let limit = UInt64(o.timeout * 1e9)
var last = Seen()
while uptimeNs() - start < limit {
    let t = uptimeNs()
    if let w = findWindow(o, pid: pid), let image = capture(w.0), let l = luma(image) {
        last = look(l, o, baseline: base)
        if last.ok {
            print("SEEN \(t) \(w.0)")
            if let path = o.save { savePNG(image, path) }
            exit(0)
        }
    }
    usleep(useconds_t(o.intervalMs * 1000))
}
print("TIMEOUT")
FileHandle.standardError.write(Data("pixelwatch: last look: \(last.description)\n".utf8))
exit(1)
