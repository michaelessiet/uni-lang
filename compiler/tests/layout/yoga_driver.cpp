// Reads layout cases on standard input, lays each out with Yoga, and prints every node's frame:
// the oracle half of the tests in compiler/tests/layout.rs, whose comment describes the format.
// `layout_driver.uni` is the other half. Built only by that test, against a Yoga checkout.

#include <yoga/Yoga.h>

#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <iostream>
#include <map>
#include <sstream>
#include <string>
#include <vector>

namespace {

struct Text {
  std::vector<float> words;
};

// Yoga's own `IntrinsicSizeMeasure` (tests/util/TestUtil.cpp), on word lengths: ten pixels a
// character and a line, words wrapped at spaces.
float textHeight(const std::vector<float>& words, float chars, float width) {
  const float perChar = 10;
  if (chars * perChar <= width) {
    return perChar;
  }
  float lines = 1;
  float current = 0;
  for (float w : words) {
    float ww = w * perChar;
    if (ww > width) {
      if (current > 0) {
        lines++;
      }
      lines++;
      current = 0;
    } else if (current + ww <= width) {
      current += ww + perChar;
    } else {
      lines++;
      current = ww + perChar;
    }
  }
  return (current == 0 ? lines - 1 : lines) * perChar;
}

YGSize measureText(YGNodeConstRef node, float width, YGMeasureMode widthMode, float height,
    YGMeasureMode heightMode) {
  const Text* text = static_cast<const Text*>(YGNodeGetContext(node));
  const float perChar = 10;
  float chars = 0;
  float longest = 0;
  for (size_t i = 0; i < text->words.size(); i++) {
    chars += text->words[i] + (i > 0 ? 1 : 0);
    longest = std::max(longest, text->words[i]);
  }
  float measuredWidth = chars * perChar;
  if (widthMode == YGMeasureModeExactly) {
    measuredWidth = width;
  } else if (widthMode == YGMeasureModeAtMost) {
    measuredWidth = std::min(measuredWidth, width);
  }
  float measuredHeight = textHeight(text->words, chars, std::max(longest * perChar, measuredWidth));
  if (heightMode == YGMeasureModeExactly) {
    measuredHeight = height;
  } else if (heightMode == YGMeasureModeAtMost) {
    measuredHeight = std::min(measuredHeight, height);
  }
  return YGSize{measuredWidth, measuredHeight};
}

struct Content {
  float width;
  float height;
};

YGSize measureContent(YGNodeConstRef node, float, YGMeasureMode, float, YGMeasureMode) {
  const Content* c = static_cast<const Content*>(YGNodeGetContext(node));
  return YGSize{c->width, c->height};
}

[[noreturn]] void fail(const std::string& message) {
  std::cerr << "yoga_driver: " << message << "\n";
  std::exit(1);
}

float number(const std::string& text) {
  if (text == "u") {
    return YGUndefined;
  }
  return std::stof(text);
}

YGAlign align(const std::string& v) {
  static const std::map<std::string, YGAlign> values = {
      {"auto", YGAlignAuto}, {"start", YGAlignFlexStart}, {"center", YGAlignCenter},
      {"end", YGAlignFlexEnd}, {"stretch", YGAlignStretch}, {"baseline", YGAlignBaseline},
      {"space-between", YGAlignSpaceBetween}, {"space-around", YGAlignSpaceAround},
      {"space-evenly", YGAlignSpaceEvenly}};
  auto it = values.find(v);
  if (it == values.end()) {
    fail("unknown alignment " + v);
  }
  return it->second;
}

// Sets a length through the setter for points, for a percentage, or for auto (when there is
// one; otherwise auto is left unset).
template <typename Points, typename Percent, typename Auto>
void length(const std::string& v, Points points, Percent percent, Auto autoSetter) {
  if (v == "auto") {
    autoSetter();
  } else if (!v.empty() && v.back() == '%') {
    percent(std::stof(v.substr(0, v.size() - 1)));
  } else {
    points(std::stof(v));
  }
}

void apply(YGNodeRef n, const std::string& key, const std::string& v) {
  auto edge = [&](YGEdge e, auto setPoints, auto setPercent, auto setAuto) {
    length(v, [&](float x) { setPoints(n, e, x); }, [&](float x) { setPercent(n, e, x); },
        [&] { setAuto(n, e); });
  };
  auto noAuto = [](YGNodeRef, YGEdge) {};
  auto marginAuto = [](YGNodeRef node, YGEdge e) { YGNodeStyleSetMarginAuto(node, e); };
  auto positionAuto = [](YGNodeRef node, YGEdge e) { YGNodeStyleSetPositionAuto(node, e); };
  auto borderPercent = [](YGNodeRef, YGEdge, float) { fail("percent border"); };
  if (key == "dir") {
    YGNodeStyleSetFlexDirection(n, v == "row" ? YGFlexDirectionRow
            : v == "row-reverse"              ? YGFlexDirectionRowReverse
            : v == "column-reverse"           ? YGFlexDirectionColumnReverse
                                              : YGFlexDirectionColumn);
  } else if (key == "justify") {
    static const std::map<std::string, YGJustify> values = {{"start", YGJustifyFlexStart},
        {"center", YGJustifyCenter}, {"end", YGJustifyFlexEnd},
        {"space-between", YGJustifySpaceBetween}, {"space-around", YGJustifySpaceAround},
        {"space-evenly", YGJustifySpaceEvenly}};
    YGNodeStyleSetJustifyContent(n, values.at(v));
  } else if (key == "ai") {
    YGNodeStyleSetAlignItems(n, align(v));
  } else if (key == "as") {
    YGNodeStyleSetAlignSelf(n, align(v));
  } else if (key == "ac") {
    YGNodeStyleSetAlignContent(n, align(v));
  } else if (key == "wrap") {
    YGNodeStyleSetFlexWrap(n, v == "wrap" ? YGWrapWrap
            : v == "wrap-reverse"         ? YGWrapWrapReverse
                                          : YGWrapNoWrap);
  } else if (key == "pos") {
    YGNodeStyleSetPositionType(n, v == "absolute" ? YGPositionTypeAbsolute : YGPositionTypeRelative);
  } else if (key == "display") {
    YGNodeStyleSetDisplay(n, v == "none" ? YGDisplayNone : YGDisplayFlex);
  } else if (key == "overflow") {
    YGNodeStyleSetOverflow(n, v == "scroll" ? YGOverflowScroll
            : v == "hidden"                 ? YGOverflowHidden
                                            : YGOverflowVisible);
  } else if (key == "grow") {
    YGNodeStyleSetFlexGrow(n, std::stof(v));
  } else if (key == "shrink") {
    YGNodeStyleSetFlexShrink(n, std::stof(v));
  } else if (key == "ar") {
    YGNodeStyleSetAspectRatio(n, std::stof(v));
  } else if (key == "basis") {
    length(v, [&](float x) { YGNodeStyleSetFlexBasis(n, x); },
        [&](float x) { YGNodeStyleSetFlexBasisPercent(n, x); }, [&] { YGNodeStyleSetFlexBasisAuto(n); });
  } else if (key == "w") {
    length(v, [&](float x) { YGNodeStyleSetWidth(n, x); },
        [&](float x) { YGNodeStyleSetWidthPercent(n, x); }, [&] { YGNodeStyleSetWidthAuto(n); });
  } else if (key == "h") {
    length(v, [&](float x) { YGNodeStyleSetHeight(n, x); },
        [&](float x) { YGNodeStyleSetHeightPercent(n, x); }, [&] { YGNodeStyleSetHeightAuto(n); });
  } else if (key == "minw") {
    length(v, [&](float x) { YGNodeStyleSetMinWidth(n, x); },
        [&](float x) { YGNodeStyleSetMinWidthPercent(n, x); }, [&] { YGNodeStyleSetMinWidth(n, YGUndefined); });
  } else if (key == "minh") {
    length(v, [&](float x) { YGNodeStyleSetMinHeight(n, x); },
        [&](float x) { YGNodeStyleSetMinHeightPercent(n, x); }, [&] { YGNodeStyleSetMinHeight(n, YGUndefined); });
  } else if (key == "maxw") {
    length(v, [&](float x) { YGNodeStyleSetMaxWidth(n, x); },
        [&](float x) { YGNodeStyleSetMaxWidthPercent(n, x); }, [&] { YGNodeStyleSetMaxWidth(n, YGUndefined); });
  } else if (key == "maxh") {
    length(v, [&](float x) { YGNodeStyleSetMaxHeight(n, x); },
        [&](float x) { YGNodeStyleSetMaxHeightPercent(n, x); }, [&] { YGNodeStyleSetMaxHeight(n, YGUndefined); });
  } else if (key == "gapc") {
    length(v, [&](float x) { YGNodeStyleSetGap(n, YGGutterColumn, x); },
        [&](float x) { YGNodeStyleSetGapPercent(n, YGGutterColumn, x); }, [] {});
  } else if (key == "gapr") {
    length(v, [&](float x) { YGNodeStyleSetGap(n, YGGutterRow, x); },
        [&](float x) { YGNodeStyleSetGapPercent(n, YGGutterRow, x); }, [] {});
  } else if (key.size() == 2 && (key[0] == 'm' || key[0] == 'p' || key[0] == 'b')) {
    YGEdge e = key[1] == 'l' ? YGEdgeLeft : key[1] == 't' ? YGEdgeTop : key[1] == 'r' ? YGEdgeRight : YGEdgeBottom;
    if (key[0] == 'm') {
      edge(e, YGNodeStyleSetMargin, YGNodeStyleSetMarginPercent, marginAuto);
    } else if (key[0] == 'p') {
      edge(e, YGNodeStyleSetPadding, YGNodeStyleSetPaddingPercent, noAuto);
    } else {
      edge(e, YGNodeStyleSetBorder, borderPercent, noAuto);
    }
  } else if (key == "left" || key == "top" || key == "right" || key == "bottom") {
    YGEdge e = key == "left" ? YGEdgeLeft : key == "top" ? YGEdgeTop : key == "right" ? YGEdgeRight : YGEdgeBottom;
    edge(e, YGNodeStyleSetPosition, YGNodeStyleSetPositionPercent, positionAuto);
  } else {
    fail("unknown style " + key);
  }
}

struct Case {
  YGConfigRef config = nullptr;
  std::vector<YGNodeRef> nodes;
  std::vector<Text*> texts;
  std::vector<Content*> contents;
  float width = YGUndefined;
  float height = YGUndefined;
  int passes = 0;

  Case() : config(YGConfigNew()) {}

  ~Case() {
    if (!nodes.empty()) {
      YGNodeFreeRecursive(nodes[0]);
    }
    for (Text* t : texts) {
      delete t;
    }
    for (Content* c : contents) {
      delete c;
    }
    YGConfigFree(config);
  }

  void compute() {
    YGNodeCalculateLayout(nodes[0], width, height, YGDirectionLTR);
    passes++;
    if (passes > 1) {
      std::printf("pass %d\n", passes);
    }
    for (size_t i = 0; i < nodes.size(); i++) {
      YGNodeRef n = nodes[i];
      std::printf("%zu %.3f %.3f %.3f %.3f\n", i, YGNodeLayoutGetLeft(n), YGNodeLayoutGetTop(n),
          YGNodeLayoutGetWidth(n), YGNodeLayoutGetHeight(n));
    }
  }
};

std::pair<std::string, std::string> split(const std::string& word) {
  auto eq = word.find('=');
  if (eq == std::string::npos) {
    fail("bad word " + word);
  }
  return {word.substr(0, eq), word.substr(eq + 1)};
}

} // namespace

int main() {
  std::string line;
  Case* c = nullptr;
  while (std::getline(std::cin, line)) {
    std::istringstream in(line);
    std::vector<std::string> words;
    for (std::string w; in >> w;) {
      words.push_back(w);
    }
    if (words.empty() || words[0][0] == '#') {
      continue;
    }
    const std::string& kind = words[0];
    if (kind == "case") {
      delete c;
      c = new Case();
      std::printf("case %s\n", words[1].c_str());
    } else if (kind == "avail") {
      c->width = number(words[1]);
      c->height = number(words[2]);
    } else if (kind == "scale") {
      YGConfigSetPointScaleFactor(c->config, std::stof(words[1]));
    } else if (kind == "node") {
      size_t id = std::stoul(words[1]);
      long parent = std::stol(words[2]);
      if (id != c->nodes.size()) {
        fail("node out of order");
      }
      YGNodeRef n = YGNodeNewWithConfig(c->config);
      c->nodes.push_back(n);
      for (size_t i = 3; i < words.size(); i++) {
        auto [key, value] = split(words[i]);
        if (key == "text") {
          Text* t = new Text();
          std::istringstream parts(value);
          for (std::string p; std::getline(parts, p, ',');) {
            t->words.push_back(std::stof(p));
          }
          c->texts.push_back(t);
          YGNodeSetContext(n, t);
          YGNodeSetMeasureFunc(n, measureText);
        } else if (key == "content") {
          auto comma = value.find(',');
          Content* ct = new Content{std::stof(value.substr(0, comma)), std::stof(value.substr(comma + 1))};
          c->contents.push_back(ct);
          YGNodeSetContext(n, ct);
          YGNodeSetMeasureFunc(n, measureContent);
        } else {
          apply(n, key, value);
        }
      }
      if (parent >= 0) {
        YGNodeRef p = c->nodes[parent];
        YGNodeInsertChild(p, n, YGNodeGetChildCount(p));
      }
    } else if (kind == "set") {
      YGNodeRef n = c->nodes[std::stoul(words[1])];
      for (size_t i = 2; i < words.size(); i++) {
        auto [key, value] = split(words[i]);
        apply(n, key, value);
      }
    } else if (kind == "compute") {
      c->compute();
    } else if (kind == "expect") {
    } else if (kind == "end") {
      if (c->passes == 0) {
        c->compute();
      }
    } else {
      fail("unknown line: " + line);
    }
  }
  delete c;
  return 0;
}
