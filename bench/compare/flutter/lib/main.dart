// The list benchmark app in Flutter: a ListView.builder of 10,000 rows. Prints FIRST_FRAME
// once the first frame has been drawn.
import 'dart:io';

import 'package:material_ui/material_ui.dart';

const count = 10000;

void main() {
  runApp(const ListApp());
  WidgetsBinding.instance.addPostFrameCallback((_) {
    stdout.writeln('FIRST_FRAME');
    stdout.flush();
  });
}

class ListApp extends StatelessWidget {
  const ListApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'List',
      debugShowCheckedModeBanner: false,
      home: Scaffold(
        backgroundColor: Colors.white,
        body: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Container(
              height: 45,
              padding: const EdgeInsets.symmetric(horizontal: 16),
              alignment: Alignment.centerLeft,
              decoration: const BoxDecoration(
                color: Color(0xFFEEEEEE),
                border: Border(bottom: BorderSide(color: Color(0xFFCCCCCC))),
              ),
              child: const Text('10,000 rows',
                  style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: Colors.black)),
            ),
            Expanded(
              child: ListView.builder(
                itemCount: count,
                itemExtent: 52,
                itemBuilder: (context, i) => Container(
                  padding: const EdgeInsets.symmetric(horizontal: 16),
                  decoration: const BoxDecoration(
                    border: Border(bottom: BorderSide(color: Color(0xFFDDDDDD))),
                  ),
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.center,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text('Row $i',
                          style: const TextStyle(
                              fontSize: 15, fontWeight: FontWeight.bold, color: Colors.black)),
                      Text('Item number $i of $count',
                          style: const TextStyle(fontSize: 13, color: Color(0xFF777777))),
                    ],
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
