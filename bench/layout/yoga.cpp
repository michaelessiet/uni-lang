// The tree of bench/layout/layout.uni laid out with Yoga, for comparison. Built against a Yoga
// checkout (compiler/tests/layout/fetch_yoga.sh fetches one):
//
//     c++ -std=c++20 -O2 -I compiler/target/yoga-v3.2.1 compiler/target/yoga-v3.2.1/yoga/*.cpp \
//         compiler/target/yoga-v3.2.1/yoga/*/*.cpp bench/layout/yoga.cpp -o yoga_bench
//     ./yoga_bench [ROUNDS]

#include <yoga/Yoga.h>

#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <vector>

namespace {

struct Text {
  float chars;
};

YGSize measureText(YGNodeConstRef node, float width, YGMeasureMode widthMode, float, YGMeasureMode) {
  float natural = static_cast<const Text*>(YGNodeGetContext(node))->chars * 10;
  float w = natural;
  if (widthMode == YGMeasureModeExactly || (widthMode == YGMeasureModeAtMost && width < natural)) {
    w = width;
  }
  float lines = 1;
  if (w > 0 && natural > w) {
    lines = std::ceil(natural / w);
  }
  return YGSize{w, lines * 15};
}

struct Content {
  float width;
  float height;
};

YGSize measureContent(YGNodeConstRef node, float, YGMeasureMode, float, YGMeasureMode) {
  auto c = static_cast<const Content*>(YGNodeGetContext(node));
  return YGSize{c->width, c->height};
}

struct Built {
  YGNodeRef root;
  std::vector<YGNodeRef> bodies;
  std::vector<Text*> texts;
  std::vector<Content*> contents;
  int nodes = 0;
};

YGNodeRef child(Built& b, YGNodeRef parent) {
  YGNodeRef n = YGNodeNew();
  YGNodeInsertChild(parent, n, YGNodeGetChildCount(parent));
  b.nodes++;
  return n;
}

void text(Built& b, YGNodeRef n, float chars) {
  b.texts.push_back(new Text{chars});
  YGNodeSetContext(n, b.texts.back());
  YGNodeSetMeasureFunc(n, measureText);
}

void content(Built& b, YGNodeRef n, float w, float h) {
  b.contents.push_back(new Content{w, h});
  YGNodeSetContext(n, b.contents.back());
  YGNodeSetMeasureFunc(n, measureContent);
}

Built build() {
  Built b;
  b.root = YGNodeNew();
  b.nodes = 1;
  YGNodeStyleSetPadding(b.root, YGEdgeAll, 16);
  YGNodeStyleSetGap(b.root, YGGutterRow, 12);
  for (int s = 0; s < 100; s++) {
    YGNodeRef section = child(b, b.root);
    YGNodeStyleSetFlexDirection(section, YGFlexDirectionRow);
    YGNodeStyleSetFlexWrap(section, YGWrapWrap);
    YGNodeStyleSetGap(section, YGGutterColumn, 8);
    YGNodeStyleSetGap(section, YGGutterRow, 8);
    for (int c = 0; c < 10; c++) {
      YGNodeRef card = child(b, section);
      YGNodeStyleSetWidth(card, 220);
      YGNodeStyleSetPadding(card, YGEdgeAll, 12);
      YGNodeStyleSetBorder(card, YGEdgeAll, 1);
      YGNodeStyleSetGap(card, YGGutterRow, 6);
      YGNodeRef header = child(b, card);
      YGNodeStyleSetFlexDirection(header, YGFlexDirectionRow);
      YGNodeStyleSetAlignItems(header, YGAlignCenter);
      YGNodeStyleSetGap(header, YGGutterColumn, 8);
      YGNodeRef icon = child(b, header);
      YGNodeStyleSetWidth(icon, 16);
      YGNodeStyleSetHeight(icon, 16);
      YGNodeRef title = child(b, header);
      YGNodeStyleSetFlexGrow(title, 1);
      YGNodeStyleSetFlexShrink(title, 1);
      text(b, title, 8 + (s + c) % 13);
      YGNodeRef badge = child(b, header);
      YGNodeStyleSetPadding(badge, YGEdgeHorizontal, 6);
      YGNodeStyleSetPadding(badge, YGEdgeVertical, 2);
      content(b, badge, 18, 12);
      YGNodeRef body = child(b, card);
      YGNodeStyleSetFlexShrink(body, 1);
      text(b, body, 20 + (s * 7 + c * 3) % 90);
      b.bodies.push_back(body);
      YGNodeRef divider = child(b, card);
      YGNodeStyleSetHeight(divider, 1);
      YGNodeRef footer = child(b, card);
      YGNodeStyleSetFlexDirection(footer, YGFlexDirectionRow);
      YGNodeStyleSetJustifyContent(footer, YGJustifySpaceBetween);
      content(b, child(b, footer), 40, 14);
      content(b, child(b, footer), 60, 14);
    }
  }
  return b;
}

void release(Built& b) {
  YGNodeFreeRecursive(b.root);
  for (auto t : b.texts) {
    delete t;
  }
  for (auto c : b.contents) {
    delete c;
  }
}

double now() {
  return std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now().time_since_epoch()).count();
}

} // namespace

int main(int argc, char** argv) {
  int rounds = argc > 1 ? std::atoi(argv[1]) : 50;
  double start = now();
  int nodes = 0;
  for (int i = 0; i < rounds; i++) {
    Built b = build();
    YGNodeCalculateLayout(b.root, 1280, 800, YGDirectionLTR);
    nodes = b.nodes;
    release(b);
  }
  std::printf("nodes: %d\n", nodes);
  std::printf("build and lay out: %.3f ms\n", (now() - start) / rounds);
  start = now();
  for (int i = 0; i < rounds; i++) {
    Built b = build();
    release(b);
  }
  std::printf("build only: %.3f ms\n", (now() - start) / rounds);

  Built b = build();
  YGNodeCalculateLayout(b.root, 1280, 800, YGDirectionLTR);
  start = now();
  for (int i = 0; i < rounds * 100; i++) {
    YGNodeCalculateLayout(b.root, 1280, 800, YGDirectionLTR);
  }
  std::printf("unchanged: %.3f ms\n", (now() - start) / (rounds * 100));
  start = now();
  for (int i = 0; i < rounds * 10; i++) {
    YGNodeRef body = b.bodies[(i % 100) * 10 + i % 10];
    static_cast<Text*>(YGNodeGetContext(body))->chars = 20 + i % 90;
    YGNodeMarkDirty(body);
    YGNodeCalculateLayout(b.root, 1280, 800, YGDirectionLTR);
  }
  std::printf("one text changed: %.3f ms\n", (now() - start) / (rounds * 10));
  start = now();
  for (int i = 0; i < rounds; i++) {
    YGNodeCalculateLayout(b.root, 1000 + i % 2 * 280, 800, YGDirectionLTR);
  }
  std::printf("window resized: %.3f ms\n", (now() - start) / rounds);
  release(b);
  return 0;
}
