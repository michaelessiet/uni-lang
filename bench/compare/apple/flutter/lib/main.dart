// The benchmark's apps in Flutter for iOS and macOS, every mode (list, list_open, chat,
// chat_replay, grid, doc, balls, hot; ../../README.md, "The apps"), with Flutter's widgets
// library alone.
//
// Each mode's script runs here in Dart, with the probe's timings (bench_probe.h, bench_ready),
// and talks to the probe on the method channel "bench" (bench_probe/): "ready" when the first
// frame is rasterized, "trigger"/"shown" around a change, "footprint", "done". Flutter draws on
// its own threads, so the frames of a scroll are Flutter's own (FrameTiming, the end of each
// frame's rasterization), handed to the probe for the same statistics as the other apps'
// (meter_end_external); the scrolls are Flutter's own too: a fling is goBallistic with the
// platform's physics, the chat's scroll a linear animateTo at the same speed.
import 'dart:async';
import 'dart:developer' show Timeline;
import 'dart:math' as math;
import 'dart:ui' show FramePhase, FrameTiming;

import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

const channel = MethodChannel('bench');

void bench(String line) {
  channel.invokeMethod<void>('command', line);
}

Future<double> env(String name, double fallback) async {
  final v = await channel.invokeMethod<num>('env', [name, fallback]);
  return v?.toDouble() ?? fallback;
}

/// What `hot` shows; run_apple.py rewrites this line to time hot reload.
String hotLabel() {
  return 'hot 0'; // HOT_LABEL
}

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  // `flutter run --dart-define=BENCH_MODE=hot` (hot reload), else the probe's (BENCH_MODE in
  // the environment, or --bench-mode).
  const defined = String.fromEnvironment('BENCH_MODE');
  final mode = defined.isNotEmpty ? defined : await channel.invokeMethod<String>('mode') ?? 'list';
  final key = GlobalKey<BenchState>();
  runApp(BenchApp(key: key, mode: mode));
  await WidgetsBinding.instance.waitUntilFirstFrameRasterized;
  bench('ready');
  await key.currentState!.script();
}

Future<void> wait(double seconds) => Future.delayed(Duration(microseconds: (seconds * 1e6).round()));

// ---- The seeded generator and what it makes: as in ../native/Sources/Bench/BenchData.swift ----

class Rand {
  Rand(this.seed);
  int seed;
  int next() {
    seed = (seed * 48271) % 2147483647;
    return seed;
  }
}

const count = 10000;
const words = ['hey', 'so', 'I', 'was', 'thinking', 'about', 'the', 'trip', 'next', 'week',
  'do', 'you', 'want', 'to', 'grab', 'lunch', 'later', 'sounds', 'good', 'what', 'time',
  'works', 'for', 'me', 'it', 'is', 'fine', 'see', 'there', 'maybe', 'tomorrow', 'ok'];

class Message {
  const Message(this.text, this.sent, this.time);
  final String text;
  final bool sent;
  final String time;
}

String two(int n) => n < 10 ? '0$n' : '$n';

List<Message> chatMessages() {
  final r = Rand(42);
  final out = <Message>[];
  for (var i = 0; i < count; i++) {
    final sent = r.next() % 2 == 0;
    final n = 1 + r.next() % 30;
    final w = [for (var k = 0; k < n; k++) words[r.next() % 32]];
    final minutes = (480 + i ~/ 4) % 1440;
    out.add(Message(w.join(' '), sent, '${two(minutes ~/ 60)}:${two(minutes % 60)}'));
  }
  return out;
}

class Cell {
  const Cell(this.label, this.hue);
  final String label;
  final int hue;
}

List<Cell> gridCells() => [for (var i = 0; i < 1000; i++) Cell('Cell $i', (i * 37) % 360)];

String documentText() {
  final b = StringBuffer();
  for (var n = 0; b.length < 2400000; n++) {
    b.write('// line $n: the quick brown fox jumps over the lazy dog\n'
        'fn item_$n(a: i64, b: i64): i64 {\n'
        '    return a * ${n % 97} + b - ${n % 13}\n'
        '}\n\n');
  }
  return b.toString();
}

class Ball {
  Ball(this.x, this.y, this.vx, this.vy, this.r, this.color);
  final double x, y, vx, vy, r;
  final Color color;
}

void growBalls(List<Ball> balls, Rand r, int n, Size size) {
  while (balls.length < n) {
    final x = (r.next() % 10000) / 10000 * size.width;
    final y = (r.next() % 10000) / 10000 * size.height;
    final radius = 4.0 + r.next() % 9;
    final vx = (100.0 + r.next() % 300) * (r.next() % 2 == 0 ? 1 : -1);
    final vy = (100.0 + r.next() % 300) * (r.next() % 2 == 0 ? 1 : -1);
    final hue = (r.next() % 360).toDouble();
    balls.add(Ball(x, y, vx, vy, radius, HSVColor.fromAHSV(1, hue, 0.7, 0.9).toColor()));
  }
}

/// Where a ball that started at p moving at v is after t seconds, bouncing in [lo, hi].
double bounce(double p, double v, double t, double lo, double hi) {
  final span = hi - lo;
  if (span <= 0) {
    return lo;
  }
  var u = (p - lo + v * t) % (2 * span);
  if (u < 0) {
    u += 2 * span;
  }
  return lo + (u > span ? 2 * span - u : u);
}

// ---- Colours (WhatsApp's) ----------------------------------------------------------------

const headerColor = Color(0xFF075E54);
const chatBackground = Color(0xFFECE5DD);
const sentColor = Color(0xFFDCF8C6);
const receivedColor = Color(0xFFFFFFFF);
const metaColor = Color(0xFF667781);
const ticksColor = Color(0xFF34B7F1);
const inputBarColor = Color(0xFFF0F0F0);
const sendColor = Color(0xFF25D366);
const avatarColor = Color(0xFFDFE5E7);
const black = Color(0xFF000000);
const white = Color(0xFFFFFFFF);

// ---- The app -------------------------------------------------------------------------------

class BenchApp extends StatefulWidget {
  const BenchApp({super.key, required this.mode});
  final String mode;

  @override
  State<BenchApp> createState() => BenchState();
}

class BenchState extends State<BenchApp> with SingleTickerProviderStateMixin {
  String get mode => widget.mode;

  final scroll = ScrollController();
  bool open = false;
  List<Message> messages = [];
  List<Cell> cells = [];
  String? prepared;
  final doc = TextEditingController();
  bool docOpen = false;
  final focus = FocusNode();

  final balls = <Ball>[];
  final rand = Rand(7);
  int ballCount = 0;
  Size field = const Size(400, 600);
  final time = ValueNotifier<double>(0);
  Ticker? ticker;

  @override
  void initState() {
    super.initState();
    open = mode != 'list_open';
    if (mode == 'chat' || mode == 'chat_replay') {
      messages = chatMessages();
    }
  }

  @override
  void dispose() {
    ticker?.dispose();
    super.dispose();
  }

  /// `name` changes now: setState, and the probe times it to the first frame showing it.
  void change(String name, VoidCallback f) {
    bench('trigger $name');
    setState(f);
    SchedulerBinding.instance.addPostFrameCallback((_) => bench('shown $name'));
  }

  Future<void> script() async {
    switch (mode) {
      case 'list':
      case 'chat':
        await wait(1);
        bench('footprint footprint');
        await wait(0.5);
        await (mode == 'list' ? flings() : chatScroll());
        bench('footprint footprint_scrolled');
        bench('done');
      case 'list_open':
        await wait(1);
        change('list_open', () => open = true);
        await wait(1);
        bench('footprint footprint');
        bench('done');
      case 'chat_replay':
        await wait(1);
        await replay();
      case 'grid':
        await wait(0.5);
        change('grid_first', () => cells = gridCells());
        await wait(1);
        change('restyle', () => cells = [for (final c in cells) Cell(c.label, (c.hue + 180) % 360)]);
        await wait(1);
        change('insert', () => cells = [
              for (var k = 0; k < 100; k++) Cell('New $k', (k * 37 + 90) % 360),
              ...cells,
            ]);
        await wait(1);
        bench('footprint footprint');
        bench('done');
      case 'doc':
        await wait(0.5);
        prepared = documentText();
        await wait(1);
        change('doc_open', () {
          doc.text = prepared!;
          docOpen = true;
        });
        await wait(1);
        bench('footprint footprint');
        bench('done');
      case 'balls':
        await wait(1);
        await ramp();
    }
  }

  // ---- Frames, from Flutter's own timings ----

  final frames = <double>[];
  double spanStart = 0, spanEnd = 0;

  void onTimings(List<FrameTiming> timings) {
    for (final t in timings) {
      frames.add(t.timestampInMicroseconds(FramePhase.rasterFinish) / 1e6);
    }
  }

  void meterBegin() {
    frames.clear();
    SchedulerBinding.instance.addTimingsCallback(onTimings);
    spanStart = Timeline.now / 1e6;
    bench('meter_begin_external');
  }

  /// The span is over; Flutter reports its frames' timings in batches (up to a second late).
  Future<void> meterEnd(String name) async {
    spanEnd = Timeline.now / 1e6;
    bench('meter_stop_external');
    await wait(1.2);
    SchedulerBinding.instance.removeTimingsCallback(onTimings);
    var inSpan = frames.where((t) => t >= spanStart && t <= spanEnd).toList();
    var method = 'frametiming';
    if (inSpan.isEmpty) {
      // Not Timeline's clock after all: every frame since the span began, labelled so.
      inSpan = List.of(frames);
      method = 'frametiming-unclipped';
    }
    bench('meter_end_external $name $method ${inSpan.map((t) => t.toStringAsFixed(6)).join(' ')}');
  }

  /// BENCH_FLINGS flings 1.5 s apart, down then up, at BENCH_FLING_V pt/s, slowing as the
  /// platform's flings do.
  Future<void> flings() async {
    final v = await env('BENCH_FLING_V', 24000);
    final n = (await env('BENCH_FLINGS', 4)).round();
    meterBegin();
    for (var i = 0; i < n; i++) {
      final position = scroll.position;
      if (position is ScrollPositionWithSingleContext) {
        position.goBallistic(i.isEven ? v : -v);
      }
      await wait(1.5);
    }
    await meterEnd('list_scroll');
  }

  /// Toward the oldest message at BENCH_CHAT_SPEED pt/s for BENCH_CHAT_SECONDS, or to the top.
  Future<void> chatScroll() async {
    final speed = await env('BENCH_CHAT_SPEED', 20000);
    final seconds = await env('BENCH_CHAT_SECONDS', 20);
    meterBegin();
    // The list is reversed: the oldest messages are at the largest offsets. Its extent grows
    // as rows are built, so the scroll goes on in one-second legs.
    final end = DateTime.now().add(Duration(milliseconds: (seconds * 1000).round()));
    while (DateTime.now().isBefore(end)) {
      final p = scroll.position;
      if (p.pixels >= p.maxScrollExtent) {
        break;
      }
      final target = math.min(p.pixels + speed, p.maxScrollExtent);
      final ms = ((target - p.pixels) / speed * 1000).round().clamp(1, 1000);
      await scroll.animateTo(target, duration: Duration(milliseconds: ms), curve: Curves.linear);
    }
    await meterEnd('chat_scroll');
  }

  /// A message appended every 16 ms for BENCH_REPLAY_SECONDS, the list kept at the newest.
  Future<void> replay() async {
    final seconds = await env('BENCH_REPLAY_SECONDS', 5);
    meterBegin();
    var k = 0;
    final timer = Timer.periodic(const Duration(milliseconds: 16), (_) {
      final m = messages[(k * 7919) % count];
      k++;
      setState(() => messages = [...messages, m]);
    });
    await wait(seconds);
    timer.cancel();
    await meterEnd('chat_replay');
    bench('line chat_replay_appended $k');
    bench('footprint footprint');
    bench('done');
  }

  /// N grows by BENCH_BALLS_STEP while two 1-second windows in a row hold 57 fps (frames
  /// built, which Flutter paces to its rasterizer); four windows at one N that do not end it.
  Future<void> ramp() async {
    var n = (await env('BENCH_BALLS_START', 500)).round();
    final step = (await env('BENCH_BALLS_STEP', 500)).round();
    final limit = await env('BENCH_BALLS_SECONDS', 240);
    var best = 0, passes = 0, windows = 0, frameCount = 0;
    final done = Completer<void>();
    final began = DateTime.now();
    var windowStart = began;
    setState(() {
      ballCount = n;
      growBalls(balls, rand, n, field);
    });
    ticker = createTicker((elapsed) {
      time.value = elapsed.inMicroseconds / 1e6;
      frameCount++;
      final now = DateTime.now();
      final ms = now.difference(windowStart).inMicroseconds / 1000;
      if (ms < 1000) {
        return;
      }
      final fps = frameCount * 1000 / ms;
      bench('line balls_${n}_fps ${fps.toStringAsFixed(2)}');
      frameCount = 0;
      windowStart = now;
      windows++;
      passes = fps >= 57 ? passes + 1 : 0;
      if (passes >= 2) {
        best = n;
        n += step;
        passes = 0;
        windows = 0;
        setState(() {
          ballCount = n;
          growBalls(balls, rand, n, field);
        });
      } else if (windows >= 4 || now.difference(began).inSeconds > limit) {
        ticker!.stop();
        done.complete();
      }
    });
    ticker!.start();
    await done.future;
    bench('line balls_max_n $best');
    bench('line balls_method dart-ticker');
    bench('footprint footprint');
    bench('done');
  }

  // ---- Screens ----

  @override
  Widget build(BuildContext context) {
    final Widget screen;
    switch (mode) {
      case 'chat':
      case 'chat_replay':
        screen = chatScreen(context);
      case 'grid':
        screen = Column(children: [header('Grid'), Expanded(child: grid())]);
      case 'doc':
        screen = Column(children: [
          header('Document'),
          Expanded(child: docOpen ? editor() : placeholder('The document opens in a second.')),
        ]);
      case 'balls':
        screen = Column(children: [header('Balls'), Expanded(child: ballField())]);
      case 'hot':
        final label = hotLabel();
        SchedulerBinding.instance.addPostFrameCallback((_) => bench('hot $label'));
        screen = placeholder(label);
      default:
        screen = Column(children: [
          header('10,000 rows'),
          Expanded(child: open ? list() : placeholder('The list opens in a second.')),
        ]);
    }
    return WidgetsApp(
      color: headerColor,
      debugShowCheckedModeBanner: false,
      builder: (context, _) => DefaultTextStyle(
        style: const TextStyle(fontSize: 15, color: black),
        child: ColoredBox(color: white, child: SafeArea(bottom: false, child: screen)),
      ),
    );
  }

  Widget header(String title) => Container(
        height: 44,
        padding: const EdgeInsets.symmetric(horizontal: 16),
        alignment: Alignment.centerLeft,
        decoration: const BoxDecoration(
          color: Color(0xFFEEEEEE),
          border: Border(bottom: BorderSide(color: Color(0xFFCCCCCC), width: 0.5)),
        ),
        child: Text(title, style: const TextStyle(fontSize: 16, fontWeight: FontWeight.bold)),
      );

  Widget placeholder(String text) =>
      Center(child: Text(text, style: const TextStyle(color: Color(0xFF888888))));

  Widget list() => ListView.builder(
        controller: scroll,
        itemCount: count,
        itemExtent: 52,
        itemBuilder: (context, i) => Container(
          padding: const EdgeInsets.symmetric(horizontal: 16),
          decoration: const BoxDecoration(
            border: Border(bottom: BorderSide(color: Color(0xFFDDDDDD), width: 0.5)),
          ),
          child: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('Row $i', style: const TextStyle(fontWeight: FontWeight.bold)),
              Text('Item number $i of $count',
                  style: const TextStyle(fontSize: 13, color: Color(0xFF777777))),
            ],
          ),
        ),
      );

  Widget chatScreen(BuildContext context) {
    final width = MediaQuery.sizeOf(context).width;
    final n = messages.length;
    return Column(children: [
      Container(
        height: 56,
        color: headerColor,
        padding: const EdgeInsets.symmetric(horizontal: 12),
        child: Row(children: [
          Container(
            width: 36,
            height: 36,
            margin: const EdgeInsets.only(right: 10),
            alignment: Alignment.center,
            decoration: const BoxDecoration(color: avatarColor, shape: BoxShape.circle),
            child: const Text('A', style: TextStyle(fontWeight: FontWeight.bold, color: headerColor)),
          ),
          const Column(
            mainAxisAlignment: MainAxisAlignment.center,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('Alice', style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: white)),
              Text('online', style: TextStyle(fontSize: 12, color: white)),
            ],
          ),
        ]),
      ),
      Expanded(
        child: ColoredBox(
          color: chatBackground,
          child: ListView.builder(
            controller: scroll,
            reverse: true,
            padding: const EdgeInsets.symmetric(vertical: 6),
            itemCount: n,
            itemBuilder: (context, i) => bubble(messages[n - 1 - i], width - 76),
          ),
        ),
      ),
      Container(
        height: 52,
        color: inputBarColor,
        padding: const EdgeInsets.symmetric(horizontal: 8),
        child: Row(children: [
          Expanded(
            child: Container(
              height: 36,
              margin: const EdgeInsets.only(right: 8),
              padding: const EdgeInsets.symmetric(horizontal: 14),
              alignment: Alignment.centerLeft,
              decoration: BoxDecoration(color: white, borderRadius: BorderRadius.circular(18)),
              child: const Text('Message', style: TextStyle(color: Color(0xFF888888))),
            ),
          ),
          Container(
            width: 36,
            height: 36,
            decoration: const BoxDecoration(color: sendColor, shape: BoxShape.circle),
          ),
        ]),
      ),
    ]);
  }

  Widget bubble(Message m, double maxWidth) => Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
        child: Align(
          alignment: m.sent ? Alignment.centerRight : Alignment.centerLeft,
          child: ConstrainedBox(
            constraints: BoxConstraints(maxWidth: maxWidth),
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
              decoration: BoxDecoration(
                color: m.sent ? sentColor : receivedColor,
                borderRadius: BorderRadius.circular(8),
              ),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  Text(m.text),
                  Text.rich(
                    TextSpan(text: m.time, children: [
                      if (m.sent) const TextSpan(text: ' ✓✓', style: TextStyle(color: ticksColor)),
                    ]),
                    style: const TextStyle(fontSize: 11, color: metaColor),
                  ),
                ],
              ),
            ),
          ),
        ),
      );

  Widget grid() => GridView.builder(
        controller: scroll,
        padding: const EdgeInsets.all(4),
        gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(crossAxisCount: 5, mainAxisExtent: 64),
        itemCount: cells.length,
        itemBuilder: (context, i) {
          final c = cells[i];
          return Column(children: [
            Container(
              width: 40,
              height: 40,
              margin: const EdgeInsets.only(top: 4),
              decoration: BoxDecoration(
                color: HSVColor.fromAHSV(1, c.hue.toDouble(), 0.6, 0.9).toColor(),
                borderRadius: BorderRadius.circular(6),
              ),
            ),
            Text(c.label, style: const TextStyle(fontSize: 12)),
          ]);
        },
      );

  Widget editor() => Padding(
        padding: const EdgeInsets.all(8),
        child: EditableText(
          controller: doc,
          focusNode: focus,
          style: const TextStyle(fontSize: 13, fontFamily: 'Menlo', color: black),
          cursorColor: black,
          backgroundCursorColor: const Color(0xFF888888),
          maxLines: null,
          expands: true,
        ),
      );

  Widget ballField() => LayoutBuilder(builder: (context, constraints) {
        field = constraints.biggest;
        return Stack(children: [
          Positioned.fill(
            child: CustomPaint(painter: BallsPainter(balls, ballCount, time)),
          ),
          Positioned(
            left: 8,
            top: 8,
            child: Text('$ballCount balls', style: const TextStyle(fontSize: 13, fontWeight: FontWeight.bold)),
          ),
        ]);
      });
}

class BallsPainter extends CustomPainter {
  BallsPainter(this.balls, this.n, this.time) : super(repaint: time);
  final List<Ball> balls;
  final int n;
  final ValueNotifier<double> time;

  @override
  void paint(Canvas canvas, Size size) {
    final t = time.value;
    final paint = Paint();
    for (var i = 0; i < n && i < balls.length; i++) {
      final b = balls[i];
      paint.color = b.color;
      canvas.drawCircle(
        Offset(bounce(b.x, b.vx, t, b.r, size.width - b.r), bounce(b.y, b.vy, t, b.r, size.height - b.r)),
        b.r,
        paint,
      );
    }
  }

  @override
  bool shouldRepaint(BallsPainter old) => old.n != n;
}
