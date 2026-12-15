// The benchmark app in Flutter, one mode at a time (SPEC.md, BENCH_MODE):
//   list   ListView.builder of 10,000 rows; i inserts 1,000 rows at the top, t restyles every
//          row; with BENCH_OPEN=1 it starts empty and o opens the list
//   chat   a WhatsApp-style chat of 10,000 messages, ListView.builder(reverse: true); s scrolls
//          from the bottom to the top at 24,000 px/s, c appends a message every 16 ms for 5 s
//   balls  BENCH_BALLS circles bouncing, drawn by one CustomPainter
//   grid   o opens a GridView.builder of 1,000 cells; t changes every cell's colour, i adds 100
//          cells at the start
//   doc    o opens BENCH_DOC in a TextField
// Prints FIRST_FRAME and `BENCH first_frame_ms=` (since the process started) once the first
// frame has been drawn and the next one begun, and `BENCH <name>_ms=` from a key to the same
// point after its change.
import 'dart:async';
import 'dart:ffi' hide Size;
import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

final env = Platform.environment;
final mode = env['BENCH_MODE'] ?? 'list';
const w = 400.0, h = 700.0;

// ---- timing: process start from /proc/self/stat, now from CLOCK_BOOTTIME (dart:ffi).

final class Timespec extends Struct {
  @Int64()
  external int sec;
  @Int64()
  external int nsec;
}

final _libc = DynamicLibrary.process();
final _clock = _libc.lookupFunction<Int32 Function(Int32, Pointer<Timespec>), int Function(int, Pointer<Timespec>)>('clock_gettime');
final _malloc = _libc.lookupFunction<Pointer<Void> Function(IntPtr), Pointer<Void> Function(int)>('malloc');
final _ts = _malloc(16).cast<Timespec>();

double sinceStartMs() {
  final stat = File('/proc/self/stat').readAsStringSync();
  final ticks = int.parse(stat.substring(stat.lastIndexOf(')') + 2).split(' ')[19]);
  _clock(7 /* CLOCK_BOOTTIME */, _ts);
  return (_ts.ref.sec + _ts.ref.nsec / 1e9 - ticks / 100) * 1000;
}

void say(String line) {
  stdout.writeln(line);
  stdout.flush();
}

/// Calls `done` once the frame being built now has been drawn: after it, the next frame begins.
void presented(void Function() done) {
  SchedulerBinding.instance.addPostFrameCallback((_) {
    SchedulerBinding.instance.scheduleFrame();
    SchedulerBinding.instance.addPostFrameCallback((_) => done());
  });
}

void timed(String name, Stopwatch t0) => presented(() => say('BENCH $name=${(t0.elapsedMicroseconds / 1000).toStringAsFixed(1)}'));

final keys = <String, void Function(Stopwatch)>{};

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  HardwareKeyboard.instance.addHandler((e) {
    if (e is KeyDownEvent && e.character != null && keys[e.character] != null) {
      keys[e.character]!(Stopwatch()..start());
      return true;
    }
    return false;
  });
  final Widget home = switch (mode) {
    'chat' => const ChatScreen(),
    'balls' => const BallsScreen(),
    'grid' => const GridScreen(),
    'doc' => const DocScreen(),
    _ => const ListScreen(),
  };
  runApp(MaterialApp(
    title: 'List',
    debugShowCheckedModeBanner: false,
    home: Scaffold(backgroundColor: Colors.white, body: home),
  ));
  presented(() => say('FIRST_FRAME\nBENCH first_frame_ms=${sinceStartMs().toStringAsFixed(1)}'));
}

Widget header(String text) => Container(
      height: 45,
      padding: const EdgeInsets.symmetric(horizontal: 16),
      alignment: Alignment.centerLeft,
      decoration: const BoxDecoration(
        color: Color(0xFFEEEEEE),
        border: Border(bottom: BorderSide(color: Color(0xFFCCCCCC))),
      ),
      child: Text(text, style: const TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: Colors.black)),
    );

String thousands(int n) => '${n ~/ 1000},${(n % 1000).toString().padLeft(3, '0')}';

// ---- list

class ListScreen extends StatefulWidget {
  const ListScreen({super.key});
  @override
  State<ListScreen> createState() => _ListState();
}

class _ListState extends State<ListScreen> {
  final items = [for (var i = 0; i < 10000; i++) 'Row $i'];
  bool open = env['BENCH_OPEN'] != '1', alt = false;

  @override
  void initState() {
    super.initState();
    keys['o'] = (t0) {
      if (open) return;
      setState(() => open = true);
      timed('list_open_ms', t0);
    };
    keys['i'] = (t0) {
      setState(() => items.insertAll(0, [for (var k = 0; k < 1000; k++) 'New row $k']));
      timed('insert_ms', t0);
    };
    keys['t'] = (t0) {
      setState(() => alt = !alt);
      timed('restyle_ms', t0);
    };
  }

  @override
  Widget build(BuildContext context) {
    final n = items.length;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      header(open ? '${thousands(n)} rows' : 'List'),
      if (open)
        Expanded(
          child: Container(
            color: alt ? const Color(0xFFFFF8E1) : Colors.white,
            child: ListView.builder(
              itemCount: n,
              itemExtent: 52,
              itemBuilder: (context, i) => Container(
                padding: const EdgeInsets.symmetric(horizontal: 16),
                decoration: const BoxDecoration(border: Border(bottom: BorderSide(color: Color(0xFFDDDDDD)))),
                child: Column(
                  mainAxisAlignment: MainAxisAlignment.center,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(items[i],
                        style: TextStyle(
                            fontSize: 15, fontWeight: FontWeight.bold, color: alt ? const Color(0xFF1A56DB) : Colors.black)),
                    Text('Item number $i of $n',
                        style: TextStyle(fontSize: 13, color: alt ? const Color(0xFFB45309) : const Color(0xFF777777))),
                  ],
                ),
              ),
            ),
          ),
        ),
    ]);
  }
}

// ---- chat (the message generator is the same in every app: SPEC.md)

const words = [
  'lorem', 'ipsum', 'dolor', 'sit', 'amet', 'consectetur', 'adipiscing', 'elit', 'sed', 'do', 'eiusmod', 'tempor', //
  'incididunt', 'ut', 'labore', 'et', 'dolore', 'magna', 'aliqua', 'enim', 'ad', 'minim', 'veniam', 'quis', 'nostrud',
  'exercitation', 'ullamco', 'laboris', 'nisi', 'aliquip', 'ex', 'ea', 'commodo', 'consequat', 'duis', 'aute', 'irure',
  'in', 'reprehenderit', 'voluptate', 'velit', 'esse', 'cillum', 'fugiat', 'nulla', 'pariatur',
];

class Message {
  final String text, time;
  final bool sent;
  Message(this.text, this.time, this.sent);
}

Message message(int i) {
  final h = (i * 2654435761) & 0xFFFFFFFF;
  var n = 1 + h % 12;
  if (h % 5 == 0) n += 12 + (h >> 8) % 20;
  final start = (h >> 4) % words.length;
  final text = [for (var k = 0; k < n; k++) words[(start + k) % words.length]].join(' ');
  final time = '${((9 + i ~/ 60) % 24).toString().padLeft(2, '0')}:${(i % 60).toString().padLeft(2, '0')}';
  return Message(text[0].toUpperCase() + text.substring(1), time, (h >> 12) & 1 == 0);
}

class ChatScreen extends StatefulWidget {
  const ChatScreen({super.key});
  @override
  State<ChatScreen> createState() => _ChatState();
}

class _ChatState extends State<ChatScreen> with SingleTickerProviderStateMixin {
  int count = 10000;
  final controller = ScrollController();
  Ticker? ticker;

  @override
  void initState() {
    super.initState();
    // (a) From the bottom to the top at 24,000 px/s, a step each frame (the list is reversed:
    // up is a larger offset).
    keys['s'] = (_) {
      final from = controller.offset;
      ticker = createTicker((elapsed) {
        final p = controller.position;
        final to = from + 24000 * elapsed.inMicroseconds / 1e6;
        // The list's length is estimated until its last rows are built: it keeps going to
        // the end as it is found (and draws nothing new once there).
        controller.jumpTo(math.min(to, p.maxScrollExtent));
      })
        ..start();
    };
    // (b) A message every 16 ms for 5 s; a reversed list stays at its bottom.
    keys['c'] = (_) {
      final t0 = Stopwatch()..start();
      Timer.periodic(const Duration(milliseconds: 16), (t) {
        setState(() => count++);
        if (t0.elapsedMilliseconds >= 5000) t.cancel();
      });
    };
  }

  @override
  void dispose() {
    ticker?.dispose();
    super.dispose();
  }

  Widget bubble(int i) {
    final m = message(i);
    return Align(
      alignment: m.sent ? Alignment.centerRight : Alignment.centerLeft,
      child: Container(
        constraints: const BoxConstraints(maxWidth: 280),
        margin: const EdgeInsets.symmetric(horizontal: 10, vertical: 2),
        padding: const EdgeInsets.fromLTRB(8, 6, 8, 4),
        decoration: BoxDecoration(
            color: m.sent ? const Color(0xFFDCF8C6) : Colors.white, borderRadius: BorderRadius.circular(8)),
        child: Column(crossAxisAlignment: CrossAxisAlignment.end, mainAxisSize: MainAxisSize.min, children: [
          Text(m.text, style: const TextStyle(fontSize: 15, height: 1.33, color: Color(0xFF111111))),
          const SizedBox(height: 2),
          Text.rich(TextSpan(children: [
            TextSpan(text: m.time),
            if (m.sent) const TextSpan(text: ' ✓✓', style: TextStyle(color: Color(0xFF34B7F1))),
          ]), style: const TextStyle(fontSize: 11, color: Color(0xFF667781))),
        ]),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Container(
        height: 56,
        color: const Color(0xFF075E54),
        padding: const EdgeInsets.symmetric(horizontal: 12),
        child: const Row(children: [
          CircleAvatar(
              radius: 18,
              backgroundColor: Color(0xFFC9D6DF),
              child: Text('AL', style: TextStyle(color: Color(0xFF075E54), fontWeight: FontWeight.bold, fontSize: 14))),
          SizedBox(width: 10),
          Column(mainAxisAlignment: MainAxisAlignment.center, crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text('Alice Lee', style: TextStyle(color: Colors.white, fontWeight: FontWeight.bold, fontSize: 16)),
            Text('online', style: TextStyle(color: Color(0xCCFFFFFF), fontSize: 12)),
          ]),
        ]),
      ),
      Expanded(
        child: Container(
          color: const Color(0xFFECE5DD),
          child: ListView.builder(
            controller: controller,
            reverse: true,
            padding: const EdgeInsets.symmetric(vertical: 6),
            itemCount: count,
            itemBuilder: (context, k) => bubble(count - 1 - k),
          ),
        ),
      ),
      Container(
        height: 56,
        color: const Color(0xFFF0F0F0),
        padding: const EdgeInsets.symmetric(horizontal: 8),
        child: Row(children: [
          Expanded(
            child: Container(
              height: 40,
              alignment: Alignment.centerLeft,
              padding: const EdgeInsets.symmetric(horizontal: 14),
              decoration: BoxDecoration(color: Colors.white, borderRadius: BorderRadius.circular(20)),
              child: const Text('Message', style: TextStyle(color: Color(0xFF8696A0), fontSize: 15)),
            ),
          ),
          const SizedBox(width: 8),
          Container(
              width: 44, height: 44, decoration: const BoxDecoration(color: Color(0xFF128C7E), shape: BoxShape.circle)),
        ]),
      ),
    ]);
  }
}

// ---- balls

class Ball {
  double x, y, r, vx, vy;
  final Paint paint;
  Ball(this.x, this.y, this.r, this.vx, this.vy, this.paint);
}

class BallsScreen extends StatefulWidget {
  const BallsScreen({super.key});
  @override
  State<BallsScreen> createState() => _BallsState();
}

class _BallsState extends State<BallsScreen> with SingleTickerProviderStateMixin {
  final balls = <Ball>[];
  final tick = ValueNotifier<int>(0);
  late final Ticker ticker;
  Duration last = Duration.zero;

  @override
  void initState() {
    super.initState();
    var s = 12345;
    double rnd() {
      s = (s * 1103515245 + 12345) & 0x7fffffff;
      return s / 2147483648;
    }

    final n = int.tryParse(env['BENCH_BALLS'] ?? '') ?? 1000;
    for (var k = 0; k < n; k++) {
      final x = rnd() * w, y = rnd() * h, r = 4 + rnd() * 8;
      var vx = 50 + rnd() * 200;
      if (rnd() < 0.5) vx = -vx;
      var vy = 50 + rnd() * 200;
      if (rnd() < 0.5) vy = -vy;
      final c = Color.fromARGB(255, 30 + (rnd() * 200).floor(), 30 + (rnd() * 200).floor(), 30 + (rnd() * 200).floor());
      balls.add(Ball(x, y, r, vx, vy, Paint()..color = c));
    }
    ticker = createTicker((now) {
      final dt = math.min(0.05, (now - last).inMicroseconds / 1e6);
      last = now;
      for (final b in balls) {
        b.x += b.vx * dt;
        b.y += b.vy * dt;
        if (b.x < b.r) (b.x = b.r, b.vx = b.vx.abs());
        if (b.x > w - b.r) (b.x = w - b.r, b.vx = -b.vx.abs());
        if (b.y < b.r) (b.y = b.r, b.vy = b.vy.abs());
        if (b.y > h - b.r) (b.y = h - b.r, b.vy = -b.vy.abs());
      }
      tick.value++;
    })
      ..start();
  }

  @override
  void dispose() {
    ticker.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => CustomPaint(painter: BallsPainter(balls, tick), size: Size.infinite);
}

class BallsPainter extends CustomPainter {
  final List<Ball> balls;
  BallsPainter(this.balls, Listenable repaint) : super(repaint: repaint);

  @override
  void paint(Canvas canvas, Size size) {
    for (final b in balls) {
      canvas.drawCircle(Offset(b.x, b.y), b.r, b.paint);
    }
  }

  @override
  bool shouldRepaint(BallsPainter old) => true;
}

// ---- grid

const palette = [
  Color(0xFFE53935), Color(0xFF8E24AA), Color(0xFF3949AB), Color(0xFF039BE5), //
  Color(0xFF00897B), Color(0xFF7CB342), Color(0xFFFDD835), Color(0xFFFB8C00),
];

class GridScreen extends StatefulWidget {
  const GridScreen({super.key});
  @override
  State<GridScreen> createState() => _GridState();
}

class _GridState extends State<GridScreen> {
  final ids = [for (var k = 0; k < 1000; k++) k];
  bool open = false;
  int shift = 0, made = 1000;

  @override
  void initState() {
    super.initState();
    keys['o'] = (t0) {
      if (open) return;
      setState(() => open = true);
      timed('grid_open_ms', t0);
    };
    keys['t'] = (t0) {
      setState(() => shift++);
      timed('grid_restyle_ms', t0);
    };
    keys['i'] = (t0) {
      setState(() => ids.insertAll(0, [for (var k = 0; k < 100; k++) made++]));
      timed('grid_insert_ms', t0);
    };
  }

  @override
  Widget build(BuildContext context) {
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      header(open ? 'Grid: ${ids.length} cells' : 'Grid'),
      if (open)
        Expanded(
          child: GridView.builder(
            gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(crossAxisCount: 8, mainAxisExtent: 56),
            itemCount: ids.length,
            itemBuilder: (context, i) {
              final id = ids[i];
              return Column(mainAxisAlignment: MainAxisAlignment.center, children: [
                Container(
                    width: 28,
                    height: 28,
                    decoration:
                        BoxDecoration(color: palette[(id + shift) % 8], borderRadius: BorderRadius.circular(4))),
                const SizedBox(height: 3),
                Text(id < 1000 ? '$id' : 'N${id - 1000}', style: const TextStyle(fontSize: 11, color: Color(0xFF333333))),
              ]);
            },
          ),
        ),
    ]);
  }
}

// ---- doc

class DocScreen extends StatefulWidget {
  const DocScreen({super.key});
  @override
  State<DocScreen> createState() => _DocState();
}

class _DocState extends State<DocScreen> {
  TextEditingController? controller;

  @override
  void initState() {
    super.initState();
    keys['o'] = (t0) {
      if (controller != null) return;
      final text = File(env['BENCH_DOC']!).readAsStringSync();
      setState(() => controller = TextEditingController(text: text));
      timed('doc_open_ms', t0);
    };
  }

  @override
  Widget build(BuildContext context) {
    final c = controller;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      header(c == null ? 'Document' : 'Document: ${(c.text.length / 1e6).toStringAsFixed(1)} MB'),
      if (c != null)
        Expanded(
          child: TextField(
            controller: c,
            maxLines: null,
            expands: true,
            style: const TextStyle(fontFamily: 'monospace', fontSize: 13),
            decoration: const InputDecoration(border: InputBorder.none, contentPadding: EdgeInsets.all(4)),
          ),
        ),
    ]);
  }
}
