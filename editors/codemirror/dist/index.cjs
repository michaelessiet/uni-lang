var __defProp = Object.defineProperty;
var __getOwnPropDesc = Object.getOwnPropertyDescriptor;
var __getOwnPropNames = Object.getOwnPropertyNames;
var __hasOwnProp = Object.prototype.hasOwnProperty;
var __export = (target, all) => {
  for (var name in all)
    __defProp(target, name, { get: all[name], enumerable: true });
};
var __copyProps = (to, from, except, desc) => {
  if (from && typeof from === "object" || typeof from === "function") {
    for (let key of __getOwnPropNames(from))
      if (!__hasOwnProp.call(to, key) && key !== except)
        __defProp(to, key, { get: () => from[key], enumerable: !(desc = __getOwnPropDesc(from, key)) || desc.enumerable });
  }
  return to;
};
var __toCommonJS = (mod) => __copyProps(__defProp({}, "__esModule", { value: true }), mod);

// src/index.js
var index_exports = {};
__export(index_exports, {
  parser: () => parser,
  uni: () => uni,
  uniHighlighting: () => uniHighlighting,
  uniKeywordCompletion: () => uniKeywordCompletion,
  uniKeywords: () => uniKeywords,
  uniLanguage: () => uniLanguage,
  uniLocalCompletion: () => uniLocalCompletion,
  uniSnippets: () => uniSnippets
});
module.exports = __toCommonJS(index_exports);

// src/parser.js
var import_lr2 = require("@lezer/lr");

// src/tokens.js
var import_lr = require("@lezer/lr");

// src/parser.terms.js
var newline = 239;
var fieldName = 240;
var memberKw = 241;
var structBrace = 1;
var blockBrace = 2;
var genericOpen = 3;
var closureOpen = 4;
var FormatSpec = 5;
var shiftRight = 242;
var greaterEqual = 243;
var shiftRightAssign = 244;
var constIdent = 245;
var noneKw = 6;
var parenR = 14;
var parenL = 15;
var braceR = 25;
var InterpolationStart = 27;
var bracketR = 41;
var bracketL = 42;
var _if = 45;
var braceL = 51;
var match = 55;
var arrow = 64;
var _while = 195;
var _for = 197;

// src/tokens.js
var NL = 10;
var CR = 13;
var SPACE = 32;
var TAB = 9;
var KEYWORD_NAMES = /* @__PURE__ */ new Set([
  "any",
  "as",
  "assert",
  "async",
  "await",
  "break",
  "const",
  "continue",
  "defer",
  "else",
  "enum",
  "export",
  "extern",
  "fn",
  "for",
  "if",
  "implements",
  "import",
  "in",
  "interface",
  "match",
  "mut",
  "own",
  "pub",
  "return",
  "shared",
  "struct",
  "test",
  "type",
  "unsafe",
  "var",
  "void",
  "weak",
  "while"
]);
function isWordStart(c) {
  return c >= 97 && c <= 122 || c >= 65 && c <= 90 || c == 95;
}
function isWordChar(c) {
  return isWordStart(c) || c >= 48 && c <= 57;
}
var Context = class {
  constructor(parent, header) {
    this.parent = parent;
    this.header = header;
    this.hash = (parent ? parent.hash * 31 : 7) + (header ? 3 : 5) | 0;
  }
};
var root = new Context(null, false);
function pop(context) {
  while (context.header && context.parent) context = context.parent;
  return context.parent || root;
}
var trackContext = new import_lr.ContextTracker({
  start: root,
  shift(context, term) {
    switch (term) {
      case _if:
      case _while:
      case _for:
      case match:
        return new Context(context, true);
      case braceL:
        return context.header ? new Context(context.parent, false) : new Context(context, false);
      case structBrace:
      case blockBrace:
      case InterpolationStart:
      case parenL:
      case closureOpen:
      case bracketL:
        return new Context(context, false);
      case braceR:
      case parenR:
      case bracketR:
        return pop(context);
      // A match guard's header ends at the arm's `=>`.
      case newline:
      case arrow:
        return context.header && context.parent ? context.parent : context;
    }
    return context;
  },
  hash(context) {
    return context.hash;
  },
  strict: false
});
function wordAt(input, offset) {
  let word = "";
  for (let c; isWordChar(c = input.peek(offset)); offset++) word += String.fromCharCode(c);
  return word;
}
function continuesStatement(input) {
  let i = 1;
  for (; ; ) {
    let c2 = input.peek(i);
    if (c2 == SPACE || c2 == TAB || c2 == CR || c2 == NL) {
      i++;
    } else if (c2 == 47 && input.peek(i + 1) == 47) {
      while ((c2 = input.peek(i)) != NL && c2 >= 0) i++;
    } else {
      break;
    }
  }
  let c = input.peek(i), d = input.peek(i + 1);
  if (c == 46) return d != 46;
  if ((c == 63 || c == 38 || c == 124) && d == c) return true;
  return c == 101 && wordAt(input, i) == "else";
}
function typeArgsAhead(input) {
  let depth = 1, parens2 = 0, i = 1;
  for (; depth > 0; i++) {
    let c2 = input.peek(i);
    if (c2 == 60) depth++;
    else if (c2 == 62) depth--;
    else if (c2 == 40 || c2 == 91) parens2++;
    else if (c2 == 41 || c2 == 93) {
      if (--parens2 < 0) return false;
    } else if (!(isWordChar(c2) || c2 == SPACE || c2 == 44 || c2 == 63 || c2 == 59 || c2 == 42 || c2 == 46 || c2 == 58)) return false;
    if (i > 400) return false;
  }
  if (i == 2) return false;
  while (input.peek(i) == SPACE) i++;
  let c = input.peek(i);
  return c == 40 || c == 123 || c == 46 && input.peek(i + 1) != 46;
}
function closureAhead(input) {
  let depth = 1, i = 1;
  for (; depth > 0; i++) {
    let c = input.peek(i);
    if (c < 0 || i > 2e3) return false;
    if (c == 40) depth++;
    else if (c == 41) depth--;
    else if (c == 34) {
      for (i++; ; i++) {
        let s = input.peek(i);
        if (s < 0 || s == NL) return false;
        if (s == 92) i++;
        else if (s == 34) break;
      }
    }
  }
  for (let c; (c = input.peek(i)) == SPACE || c == TAB; ) i++;
  return input.peek(i) == 61 && input.peek(i + 1) == 62;
}
var SPEC = /^(?:[<>]\d+|\d*)(?:\.\d+)?x?$/;
function formatSpecLength(input) {
  let spec = "";
  for (let i = 1; i < 16; i++) {
    let c = input.peek(i);
    if (c == 125) return spec.length && SPEC.test(spec) ? i : 0;
    if (c < 0 || c == NL) return 0;
    spec += String.fromCharCode(c);
  }
  return 0;
}
var uniTokens = new import_lr.ExternalTokenizer((input, stack) => {
  let next = input.next;
  if (next == NL) {
    if (stack.canShift(newline) && !continuesStatement(input)) {
      input.advance();
      input.acceptToken(newline);
    }
  } else if (isWordStart(next)) {
    let fieldOk = stack.canShift(fieldName), memberOk = stack.canShift(memberKw);
    if (!fieldOk && !memberOk) return;
    let word = wordAt(input, 0), i = word.length;
    if (word == "c" && input.peek(i) == 34) return;
    if (fieldOk) {
      let j = i;
      for (let c; (c = input.peek(j)) == SPACE || c == TAB; ) j++;
      if (input.peek(j) == 58) {
        input.advance(i);
        input.acceptToken(fieldName);
        return;
      }
    }
    if (memberOk && KEYWORD_NAMES.has(word)) {
      input.advance(i);
      input.acceptToken(memberKw);
    }
  } else if (next == 123) {
    let context = stack.context;
    if (context && context.header) return;
    let i = -1;
    for (let c; (c = input.peek(i)) == SPACE || c == TAB; ) i--;
    let before = input.peek(i);
    if (before == 41) {
      if (stack.canShift(blockBrace)) {
        input.advance();
        input.acceptToken(blockBrace);
      }
    } else if (before == 62 || isWordChar(before)) {
      if (before != 62) {
        while (isWordChar(input.peek(i - 1))) i--;
        let first = input.peek(i);
        let cField = input.peek(i - 1) == 46 && input.peek(i - 2) == 99 && !isWordChar(input.peek(i - 3));
        if ((first < 65 || first > 90) && !cField) return;
      }
      if (stack.canShift(structBrace)) {
        input.advance();
        input.acceptToken(structBrace);
      }
    }
  } else if (next == 60) {
    if (stack.canShift(genericOpen) && typeArgsAhead(input)) {
      input.advance();
      input.acceptToken(genericOpen);
    }
  } else if (next == 40) {
    let context = stack.context;
    if (context && context.header) return;
    if (stack.canShift(closureOpen) && closureAhead(input)) {
      input.advance();
      input.acceptToken(closureOpen);
    }
  } else if (next == 62) {
    let second = input.peek(1);
    if (second == 62 && input.peek(2) == 61 && stack.canShift(shiftRightAssign)) {
      input.advance(3);
      input.acceptToken(shiftRightAssign);
    } else if (second == 62 && stack.canShift(shiftRight)) {
      input.advance(2);
      input.acceptToken(shiftRight);
    } else if (second == 61 && stack.canShift(greaterEqual)) {
      input.advance(2);
      input.acceptToken(greaterEqual);
    }
  } else if (next == 58) {
    if (stack.canShift(FormatSpec)) {
      let length = formatSpecLength(input);
      if (length) {
        input.advance(length);
        input.acceptToken(FormatSpec);
      }
    }
  }
}, { contextual: true });
var CONSTANT = /^[A-Z][A-Z0-9_]+$/;
function specializeCap(value) {
  if (value == "None") return noneKw;
  return CONSTANT.test(value) ? constIdent : -1;
}

// src/parser.js
var spec_identifier = { __proto__: null, true: 64, false: 66, null: 68, self: 70, if: 90, const: 94, else: 106, match: 110, mut: 118, return: 136, break: 140, continue: 144, async: 148, own: 154, fn: 182, extern: 184, shared: 190, weak: 192, any: 196, void: 198, await: 214, as: 246, pub: 292, export: 294, import: 296, pkg: 299, c: 309, link: 311, unsafe: 316, struct: 338, implements: 342, objc: 351, class: 353, enum: 360, interface: 372, type: 378, test: 382, var: 386, while: 390, for: 394, in: 396, assert: 404, defer: 408, select: 415 };
var parser = import_lr2.LRParser.deserialize({
  version: 14,
  states: "#(bO$tQROOOOQP'#Cp'#CpO${O`O'#CyOOQP'#DQ'#DQOOQP'#DR'#DROOQP'#DS'#DSO&}QRO'#DTO'UQRO'#DXO*UQRO'#GvO*cQQO'#DyO*qQQO'#DwOOQP'#Ee'#EeOOQP'#Eg'#EgOOQP'#Eh'#EhO*vQRO'#EdOOQP'#Hw'#HwO,mOSO'#CsO,{OWO'#CsO-ZQRO'#CgOOQP'#Gw'#GwO-zQQO'#CfO.qQQO'#FoOOQP'#Hp'#HpO2XQRO'#HcO2fQRO'#HoO2fQRO'#HoQOQQOOOOQP'#C{'#C{O2qQRO'#DYO2xQRO'#DqO%WQRO'#DdO3YQRO'#DwO3bQRO'#EiO*vQRO'#EiO*vQRO'#EjO3iQQO'#CfO3tQRO'#JQO4PQQO'#GqO4[QQO'#FyO4gQQO'#FzO4uQQO'#GQO4gQQO'#GVO4gQQO'#G]O4gQQO'#G`O4zQQO'#GbO5SQQO'#GdO2qQRO'#GfO5bQQO'#GhOOQP'#Gk'#GkOOQP'#Gl'#GlO%WQRO'#GmO%WQRO'#GoO5sQQO'#GrOOOO'#Gy'#GyO5xO`O,59eOOQP,59e,59eO8ZQRO'#H{O8hQQO,59oO8mQRO'#DwO8rQQO,59sOOQP'#Dp'#DpO%WQRO,5:ZOOQP'#Em'#EmOOQP'#En'#EnOOQP'#Eo'#EoOOQP'#Ep'#EpOOQP'#Eq'#EqOOQP'#Er'#ErOOQP'#Es'#EsOOQP'#Et'#EtOOQP'#Eu'#EuOOQP'#Ev'#EvO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO8wQRO,5;WO9UQRO,5;hO9mQRO'#FRO9zQRO,5;lO=fQQO'#FWOOQP,5;q,5;qO%WQRO,5;sO>dQRO'#FZOOQP,5;t,5;tOOQP,5;x,5;xOOQP,5;y,5;yO>tQQO,5;fOOQO'#D^'#D^O?oQQO'#DzO?zQQO'#I`O@SQQO,5:eO@XQQO'#DzO@^QRO,5:cO@|QRO,5;OO%WQRO'#CvOOOO'#Gx'#GxODQOSO,59_OOQP,59_,59_O%WQRO'#FaOOOO'#HU'#HUOD`OWO,59_OOQP'#Ci'#CiODnQRO,59ROOQP-E:u-E:uOFUQQO,59QO3tQRO,5?lOFaQQO,5?lOFfQQO,5?lOFnQQO,5<eO4gQQO,5<fOFyQQO,5<lO4gQQO,5<qO4gQQO,5<wO4gQQO,5<zO4zQQO,5<|O5SQQO,5=OOGOQRO'#DbOOQP,5<Z,5<ZOOQP,5=},5=}OOQP-E;a-E;aOGVQRO,5>ZOGbQRO'#H|OOQO'#H|'#H|O5SQQO'#D[O.qQQO,59tOGiQRO,5:]OGyQRO,5:OOHQQQO,5:cOHVQRO,5;TO*vQRO,5;TOKZQRO,5;UOOQP'#Fi'#FiON_QRO'#FhONpQRO,59QO3oQQO,59QO4zQQO,59QOOQO'#Fq'#FqOOQO'#Fr'#FrO! OQQO,5?lOOQP,5=],5=]O! WQRO,5<eOOQO'#Fu'#FuO! `QQO,5<fO4gQQO,5<lO! kQQO,5<qO! vQQO,5<wO!!OQQO,5<zO.qQQO,5<|OOQO'#D_'#D_O!!WQQO'#D`OOQO'#H}'#H}O!!iQQO,5=OO.qQQO,5=QO!!qQQO,5=SO5SQQO,5=SO!!yQRO,5=XO!#WQRO,5=ZO!%_QRO'#GtOOQP,5=^,5=^OOOO-E:w-E:wOOQP1G/P1G/PO!%lQRO,5>gO!%vQQO,5>gOOQP1G/Z1G/ZOOQP1G/_1G/_O!&RQRO1G/uO!&uQRO1G0rO!)yQRO1G0rO!,}QRO1G0rO!0RQRO1G0rO!3VQRO1G0rO!6ZQRO1G0rO!9_QRO1G0rO!<cQRO1G0rO!?gQRO1G0rO!BkQRO1G0rOOQP'#Ix'#IxO!EoQRO1G0rOOQP1G0r1G0rO!HsQRO'#EwOOQP'#Ex'#ExOOQP'#Ey'#EyOOQP'#E}'#E}OOQP'#FO'#FOOOQP'#FP'#FPOOQP1G1S1G1SO!K}QRO'#FSOOQO'#FT'#FTO!LXQQO'#FSO!L^QQO'#IyO!LfQQO,5;mO%WQRO'#FSOGOQRO'#FUOOQP1G1W1G1WOOQP'#D|'#D|O#!SQRO'#IaO#!ZQQO'#IbO#!iQRO'#IaO>tQQO'#EVO#!pQQO'#EXO>tQQO'#E]OOQP'#Ia'#IaO#!wQQO,5;rO#!|QQO'#EYO##RQQO'#EYO##WQQO'#E^O##_QQO'#EaO##mQRO1G1_O##tQRO'#F[OOQO'#F]'#F]O#$UQQO'#F[O#$ZQRO'#HTO#$kQRO'#IzO#$kQRO'#IzO#$vQQO,5;uO#${QRO1G1QO>tQQO,5:fO#(dQQO,5>zO#(rQQO,5>zOOQO1G0P1G0PO#(zQQO,5:fO#)VQRO1G/}OOQP1G/}1G/}O#*lQRO,59bOOOO-E:v-E:vOOQP1G.y1G.yO#*vQRO,5;{OOOO-E;S-E;SO#+lQRO'#ClOOQP1G.m1G.mO#+sQRO1G.lO3oQQO1G.lO4zQQO1G.lO! OQQO1G5WO3tQRO1G5WO#,RQQO1G5WO! WQRO1G2PO4gQQO1G2QO#,WQQO1G2WO! `QQO1G2QO4gQQO1G2WO! kQQO1G2]O! vQQO1G2cO#,]QQO1G2fO.qQQO1G2hO#,eQQO1G2jO#,mQQO,59|O#,rQQO,59vO#,wQRO1G/`O#1dQRO'#DfOOQP1G/j1G/jO@^QRO1G/}O#1qQRO1G0oO#4uQQO,5<SO#4}QRO,5<SO#5`QQO1G.lO#5kQRO1G.lO#5|QQO'#FsO#6_QQO'#FvO#6pQRO1G5WO#7RQQO1G5WO! OQQO1G2PO#7oQRO'#GOO>tQQO'#F|OOQP1G2Q1G2QO#7|QQO1G2QO#8RQQO1G2QO#8ZQQO1G2WO#9QQRO'#GXOOQP1G2]1G2]O#9_QQO1G2]O#9dQQO1G2]O#:QQRO'#G_OOQP1G2c1G2cO#:_QQO1G2cO>tQQO1G2fO#,`QQO1G2fOOQP1G2h1G2hO#:dQQO'#IOO#:lQQO,59zO%WQRO1G2jO>tQQO1G2jOOQP1G2l1G2lO%WQRO1G2nO5SQQO1G2nO#:qQQO1G2nO#:yQRO'#DQO#=VQRO'#GuO#=^QQO'#GuO#=cQRO'#HbO#=pQRO'#JYO#=pQRO'#JYO#={QQO,5=`O5SQQO'#GuO#>QQRO,5=fO#>_QRO1G4ROOQO-E:x-E:xO#>iQRO,5;cO#@OQRO,5;nO#@VQRO,5?eO#@dQQO,5?eOOQP1G1X1G1XO#@lQRO,5;nO#@vQQO,5;pO##_QQO,5:iO=fQQO'#ESOOQP,5:k,5:kO#@{QQO,5>|O#AVQQO,5>|OOQP,5:p,5:pO#AbQQO,5:qO#AmQQO,5:sO#ArQRO,5:wOOQP1G1^1G1^O#E^QQO,5:tO#EkQQO,5:tO#EpQRO,5:xO>tQQO,5:xO#I[QRO,5:{OOQP,5:{,5:{OOQP7+&y7+&yO%WQRO,5;vOOQP,5=o,5=oOOQP-E;R-E;RO#LvQRO,5?fOOQP1G1a1G1aO#MRQQO1G0QOOQO,5=m,5=mO#M^QQO1G4fOOQO-E;P-E;PO>tQQO1G0QOOOO1G.|1G.|O#MlQQO1G.|OOOO1G1g1G1gO#MqQQO1G1gOOQO'#Cn'#CnOOQO'#Fc'#FcOOQO'#Cm'#CmO#MvQQO'#CmO#NOQQO'#CmO#NTQQO'#HsO#N]QQO,59WO#5`QQO7+$WO#NbQRO7+$WO#NpQRO7+$WO$ RQRO7+*rO#7RQQO7+*rO! OQQO7+*rO3tQRO7+*rO! OQQO7+'kO! `QQO7+'lO4gQQO7+'rOOQP7+'l7+'lO#7|QQO7+'lO#8RQQO7+'lO$ dQQO7+'rOOQP7+'w7+'wO#9_QQO7+'wO#9dQQO7+'wOOQP7+'}7+'}O#:_QQO7+'}O>tQQO7+(QO$ lQQO7+(QOOQP7+(S7+(SO%WQRO7+(UO>tQQO7+(UOOQP1G/h1G/hO%WQRO1G/bO$ qQQO7+$zO$ yQQO'#DjOOQO'#Dl'#DlO$!_QQO'#DlO$!gQQO'#DmOOQO'#IR'#IRO$!nQQO'#DgO$!yQRO'#HOO$#WQRO'#IQO$#WQRO'#IQO$#cQQO,5:QO@XQQO'#DhO$#hQRO7+%iOOQP7+%i7+%iOOQP,5=r,5=rO$$}QQO'#FjOOQP1G1n1G1nO#4uQQO1G1nOOQP-E;U-E;UOOQP'#Fn'#FnOOQP7+$W7+$WO4zQQO7+$WO$%]QQO'#FtO$%hQQO'#JRO$%pQQO,5<_O$%uQQO'#FwO$%zQQO'#JSO$&SQQO,5<bOOQO'#Fw'#FwO$&XQQO'#FwO$&aQQO'#FxOOQP7+*r7+*rO$&hQRO7+'kO#7RQQO7+'kO$&vQRO'#JQO$&}QQO'#GPO$'SQRO'#H]O$'aQRO'#JTO$'aQRO'#JTO$'lQQO,5<jO3]QQO'#JQO4SQQO'#JQO$'qQQO,5<hO$'|QRO'#GTOOQP7+'r7+'rO>tQQO7+'rO$(ZQQO'#GYOOQP'#GZ'#GZO$(hQRO'#GYO$(vQRO'#H`O$)TQRO'#JVO$)TQRO'#JVO$)`QQO,5<sO-fQQO'#JQOOQP'#GU'#GUO$)eQRO'#HaO$)rQRO'#JXO$)rQRO'#JXO$)}QQO,5<yO$*SQRO7+(QO$*bQQO,5>jO$*sQQO,5>jOOQO1G/f1G/fO$*{QRO7+(UO$+YQQO7+(UO$+bQRO7+(YO$+iQQO7+(YO%WQRO7+(YO5SQQO7+(YO$+nQRO,5=aO%WQRO,5=aOOQP,5=|,5=|OOQP-E;`-E;`O$,OQRO,5?tOOQP1G2z1G2zO$,ZQQO,5=aP%WQRO'#GzO$,`QRO1G1YO%WQRO1G1YOOQO,5=n,5=nO$,jQRO1G5POOQO-E;Q-E;QOOQP1G1[1G1[OOQP1G0T1G0TO$,wQQO,5:nO$,|QQO,5=kO$-_QQO1G4hOOQO-E:}-E:}OOQP1G0]1G0]O%WQRO1G0]OOQP1G0_1G0_O$-iQQO'#IdO$-tQQO'#IcO>tQQO'#IdO$-|QQO1G0`O#!pQQO1G0`O$.RQRO1G0dO$1mQRO1G1bP$1zQQO'#HRO$2VQQO7+%lOOOO7+$h7+$hOOOO7+'R7+'ROOQO,59X,59XO$2bQQO,59XO$2sQRO,5>_O$2zQQO,5>_OOQP1G.r1G.rOOQP<<Gr<<GrO#5`QQO<<GrO4zQQO<<GrOOQP<<N^<<N^O$3SQRO<<N^O#7RQQO<<N^O! OQQO<<N^O$3eQRO<<KVO#7RQQO<<KVOOQP<<KW<<KWO#7|QQO<<KWO#8RQQO<<KWO$3sQQO<<K^OOQP<<K^<<K^O>tQQO<<K^OOQP<<Kc<<KcO#9_QQO<<KcOOQP<<Ki<<KiO$3{QRO<<KlO>tQQO<<KlO$4ZQRO<<KpO$4hQQO<<KpO$4pQRO7+$|OOQP<<Hf<<HfO$!gQQO'#DkOOQO,5:U,5:UOOQO,5:W,5:WO$4wQQO'#ISO$5PQQO,5:XO#0cQQO'#G}O$5UQQO,5:RO$+nQRO,5:RO%WQRO,5:ROOQP,5=j,5=jOOQP-E:|-E:|O$5aQRO,5>lOOQP1G/l1G/lOOQO,5:S,5:SO$5lQQO'#FkO$5wQQO'#JPO$6PQQO,5<UOOQP7+'Y7+'YP3oQQO'#HWO$6UQRO<<GrO>tQQO,5<`O$6dQQO,5?mO$6uQQO,5?mOOQO1G1y1G1yO>tQQO,5<cO$6}QQO,5?nO$7`QQO,5?nOOQP1G1|1G1|OOQO,5<c,5<cO$7hQQO,5<cO$7mQRO,5<dO$8RQQO,5<dOOQP<<KV<<KVO$8YQQO,5<kO>tQQO,5<kOOQP,5=w,5=wOOQP-E;Z-E;ZO$8_QRO,5?oOOQP1G2U1G2UO>tQQO'#HPO$8jQQO1G2SO$8rQRO'#GUO$9QQRO'#H^O$9_QRO'#JUO$9_QRO'#JUO$9jQQO,5<oO$9oQQO<<K^O$9zQRO,5<tO$:YQRO'#G[OOQP,5<t,5<tOOQP,5=z,5=zOOQP-E;^-E;^O$:kQRO,5?qOOQP1G2_1G2_OOQP,5={,5={OOQP-E;_-E;_O$:vQRO,5?sOOQP1G2e1G2eOOQO,5=g,5=gO$;RQQO1G4UOOQO-E:y-E:yO%WQRO<<KpOOQP<<Kt<<KtO%WQRO<<KtO$+bQRO<<KtO$;dQQO<<KtO$;iQRO'#IUOOQP'#IU'#IUOOQP1G2{1G2{OOQP'#Ds'#DsOOQP'#Du'#DuO$;vQRO1G2{O%WQRO1G2{O$;}QRO7+&tP$<XQRO'#HSOOQP1G0Y1G0YO$<cQRO7+%wO$<jQQO,5>}O$<wQQO,5>}O$=PQQO,5?OO$=[QRO7+%zO$@vQQO7+%zOOQO1G.s1G.sO$@{QQO1G.sOOQO,5=q,5=qO$ATQRO1G3yOOQO-E;T-E;TOOQPAN=^AN=^O$A[QROAN=^OOQPANCxANCxO$AjQROANCxO#7RQQOANCxOOQPAN@qAN@qO$A{QROAN@qOOQPAN@rAN@rO#7|QQOAN@rOOQPAN@xAN@xO>tQQOAN@xO$9oQQOAN@xOOQPAN@}AN@}O$BZQROANAWO%WQROANA[O$BiQQO,5:VO$BnQQO,5>nO$BuQQO,5>nOOQO1G/s1G/sOOQO,5=i,5=iOOQO-E:{-E:{O$+nQRO1G/mO%WQRO1G/mOOQP1G/m1G/mO$B}QRO1G/mO$CUQQO,5<VO$CaQQO,5?kO$CoQQO,5?kOOQP1G1p1G1pO#5`QQOAN=^O$CwQQO1G1zOOQO,5=u,5=uO$DVQQO1G5XOOQO-E;X-E;XO$DhQQO1G1}OOQO,5=v,5=vO$DvQQO1G5YOOQO-E;Y-E;YO>tQQO1G1}O$EXQRO1G2OO>tQQO1G2OO>tQQO1G2VO$EmQRO1G2VOOQP,5=x,5=xOOQP-E;[-E;[O$FRQRO,5?pOOQP1G2Z1G2ZO$F^QQOAN@xOOQP1G2`1G2`O$FfQRO'#GPO$FtQQO'#JWO$F|QQO,5<vP5SQQO'#G{O$GRQROANA[O$+bQROANA`OOQPANA`ANA`O%WQROANA`O$+nQRO7+(gO$G`QRO7+(gOOQP<<Ic<<IcOOQO,5=l,5=lO$GgQQO1G4iOOQO-E;O-E;OO>tQQO<<IfO$GtQRO<<IfOOQO7+$_7+$_P#+QQRO'#HVO#5`QQOG22xOOQPG29dG29dO$K`QROG29dOOQPG26]G26]OOQPG26^G26^O$9oQQOG26dO$F^QQOG26dOOQPG26dG26dO$KqQROG26vOOQO1G/q1G/qOOQO,5=h,5=hO$LOQQO1G4YOOQO-E:z-E:zOOQP7+%X7+%XO$LVQRO7+%XO$+nQRO7+%XOOQO1G1q1G1qOOQO,5=s,5=sO$L^QQO1G5VOOQO-E;V-E;VOOQPG22xG22xO>tQQO'#HYO$LlQQO7+'fP4gQQO'#HZO%WQRO7+'iP$LwQQO'#H[O$MVQQO7+'iO$MeQRO7+'jO$MyQRO7+'qO%WQRO7+'qO$N_QRO,5?rO$NpQQO,5?rOOQP1G2b1G2bOOQPG26zG26zO$+bQROG26zOOQP<<LR<<LRO$+nQRO<<LRP$NxQQO'#HQO% SQROAN?QO>tQQOAN?QOOQPLD(dLD(dOOQPLD/OLD/OO$F^QQOLD,OOOQPLD,OLD,OP#0cQQO'#G|O$+nQRO<<HsOOQP<<Hs<<HsP%$nQQO'#HXO%$yQQO,5=tOOQO-E;W-E;WO%%XQRO<<KTO%WQRO<<KTO%WQRO<<K]O%%cQRO<<K]OOQO,5=y,5=yO%%sQRO1G5^OOQO-E;]-E;]OOQPLD,fLD,fOOQPANAmANAmO%&UQROG24lOOQP!$( j!$( jOOQPAN>_AN>_O%)pQROAN@oO%)zQROAN@wP$FfQRO'#H_O%*[QRO1G/}O%+OQRO7+%iO@^QRO,5:cO@^QRO1G/}O%+rQQO'#DwO%WQRO'#EdO%+wQRO'#EiO%WQRO'#EiO%WQRO'#EjP*vQRO,5:ZO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%,OQRO,5;WO%,]QQO,5:cO%WQRO,5;TP%,bQRO1G/uO%.jQRO1G0rO%0{QRO1G0rO%3^QRO1G0rO%5oQRO1G0rO%8QQRO1G0rO%:cQRO1G0rO%<tQRO1G0rO%?VQRO1G0rO%AhQRO1G0rO%CyQRO1G0rO%F[QRO'#EwO%HsQRO,5;cO8mQRO'#Dw",
  stateData: "%It~O&aOS&bOSVOSWOS~OSXOU_O[bO_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P}O!XnO!]}O!fmO!h!QO!j!RO!loO!}tO#OvO#RpO#SqO#YZO#_rO$WcO$XcO$YsO$duO$owO$uxO$zyO%QzO%T{O%V|O%X}O%Z!OO%]!PO%b!SO%d!TO%g!UO&XgO&_TO&eRO&fSO&hPO&i`O&lQO'Y[O'Z]O'paO~O&W&cP~P`On!VO&m!VO&n!XO~OSXOU_O_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!XnO!l![O#R0yO#S0zO#YZO#_0{O&_TO&eRO&fSO&hPO&i`O&lQO'Y[O'Z]O'paO~O^&oP~P%WOy&oP~P%WOP!{OR!xO_!vOz!zO!r!uO!t!fO!u!fO!w!}O#Y#OO#o#PO&[!bO&]!fO&^!^O&h!aO&s!^O&w!dO&y!^O&z!^O&{!^O&|!^O&}!^O'O!^O'P!^O'Q!^O'R!^O'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO'd!eO'e!eO'f!fO'g!fO'h!fO'i!gO'j!hO'k!iO~O&W%jX&X%jXi%jX~P']O!]#UO!o#UO&e#QO^'SP~O!b#VO~OSXOU_O_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!XnO!l1iO#RpO#SqO#YZO#_rO&_TO&eRO&fSO&hPO&i`O&lQO'Y[O'Z]O'paO~Oh#YOk#XO&j#YO'o#[O~O$S#^O$U#]O'q#^O'r#[O~O&Z#`O&e#`O&f#`O~O[bO!l#eO!}#dO$WcO$XcO$d#fO~O!P#nO!]#nO#O#gO$Y#cO$o#hO$u#iO$z#jO%Q#kO%T#lO%V#mO%X#nO~P-fO!T#oO~OSXOU_O[bO_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P}O!XnO!]}O!fmO!h!QO!j!RO!loO!}tO#OvO#RpO#SqO#YZO#_rO$WcO$XcO$YsO$duO$owO$uxO$zyO%QzO%T{O%V|O%X}O%Z!OO%]!PO%b!SO%d!TO%g!UO&_TO&eRO&fSO&hPO&i`O&lQO'Y[O'Z]O'paO~O&W&VX&X&VXi&VX~P.vO&XgO&W&cXi&cX~O!P#vO~P%WO&W!eX&X!eXi!eXx!eX~P%WOSXO!}#dO~O!]#|O~P*vO$Z$RO$`$SO&e$OO~O&Z$TO&e$TO&f$UO~O!T#oO!l#eO!}#dO~O!}$XO$o#hO$u#iO~OU$YO&_$YO&e$YO&f$YO~O$v$[O~O&i`O'paO~O_$bO&_$aO&e#QO&f$aO~O_$bO!]$gO&_$aO&e#QO&f$aO~O!T$jO~On!VO&m!VO&n$mO~OP!{OR!xO_!vOz!zO!r!uO!t!fO!u!fO!w!}O#Y#OO#o#PO&[!bO&]!fO&h!aO&w!dO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO'd!eO'e!eO'f!fO'g!fO'h!fO'i!gO'j!hO'k!iO~Ox$nO^&oXy&oX~P6TO^$pO~OSXO~Oy$qO~O!f%QO!h%RO!j%SO~P*vOU%WOe%UO&Z%TO&_TO&e%TO&fSO'X%VO~O!]%^O&Y%YO^'mP~P%WOQ%_OP#taR#ta_#taz#ta!r#ta!t#ta!u#ta!w#ta#Y#ta#o#ta&W#ta&X#ta&[#ta&]#ta&^#ta&h#ta&s#ta&w#ta&y#ta&z#ta&{#ta&|#ta&}#ta'O#ta'P#ta'Q#ta'R#ta'X#ta'Z#ta'[#ta']#ta'^#ta'_#ta'`#ta'a#ta'b#ta'c#ta'd#ta'e#ta'f#ta'g#ta'h#ta'i#ta'j#ta'k#ta^#tax#tay#ta!T#tac#tai#taT#ta!b#ta~OU%aO_%fOz%eO!}%jO#O%kO#R%lO#S%lO#U%mO#V%hO&_%aO&e%aO&f%aO'X%gO!t'UP~Ox%rO&X%rO&Y%pOi'nP~P%WOU%aO_%fOz%eO!}%jO#O%kO#R%lO#S%lO#U%mO#V%hO&_%aO&e%aO&f%aO'X%gO~Oc%wO^!nXx!nX~Ox%xO^'SX~O^%zO~O&e#QO~O!T#oO~P*vOP!{OR!xO_!vOz!zO!r!uO!w!}O#Y#OO~O!t#Wa!u#Wa#o#Wa&W#Wa&X#Wa&[#Wa&]#Wa&^#Wa&h#Wa&s#Wa&w#Wa&y#Wa&z#Wa&{#Wa&|#Wa&}#Wa'O#Wa'P#Wa'Q#Wa'R#Wa'X#Wa'Z#Wa'[#Wa']#Wa'^#Wa'_#Wa'`#Wa'a#Wa'b#Wa'c#Wa'd#Wa'e#Wa'f#Wa'g#Wa'h#Wa'i#Wa'j#Wa'k#Wa^#Wax#Way#Wa!T#Wac#Wai#WaT#Wa!b#Wa~P@eOh#YOk#XO&j#YO'o&QO~O$S#^O$U#]O'q#^O'r&QO~O_&TO[Za!PZa!]Za!lZa!}Za#OZa$WZa$XZa$YZa$dZa$oZa$uZa$zZa%QZa%TZa%VZa%XZa&YZaUZa&_Za&fZa~O$Z&WO$`&XO&e$OO~O!}&ZO~O!l&[O!}&ZO~O!}&]O$o&^O$u&_O~O$v&aO~Oi&cP~P`O&XgO&W&cai&ca~O!T&pX~P6TO&W!ea&X!eai!eax!ea~P6TO!T&jO~P6TO!b&lO~O!t#]a!u#]a#o#]a&W#]a&X#]a&[#]a&]#]a&^#]a&h#]a&s#]a&w#]a&y#]a&z#]a&{#]a&|#]a&}#]a'O#]a'P#]a'Q#]a'R#]a'X#]a'Z#]a'[#]a']#]a'^#]a'_#]a'`#]a'a#]a'b#]a'c#]a'd#]a'e#]a'f#]a'g#]a'h#]a'i#]a'j#]a'k#]a^#]ax#]ay#]a!T#]ac#]ai#]aT#]a!b#]a~P@eO!t#^a!u#^a#o#^a&W#^a&X#^a&[#^a&]#^a&^#^a&h#^a&s#^a&w#^a&y#^a&z#^a&{#^a&|#^a&}#^a'O#^a'P#^a'Q#^a'R#^a'X#^a'Z#^a'[#^a']#^a'^#^a'_#^a'`#^a'a#^a'b#^a'c#^a'd#^a'e#^a'f#^a'g#^a'h#^a'i#^a'j#^a'k#^a^#^ax#^ay#^a!T#^ac#^ai#^aT#^a!b#^a~P@eO!r&nO#o$[X&W$[X&X$[Xi$[X~O#o&pO&WYa&XYaiYa~O_&sO!u&rO~O&Z$TO&e$TO~O!T&wO!u&rO$q&xO~O!T&}O!u&rO$q&xO~O!T'RO!u&rO~O!u&rO&s'UO~O_$bO&_$aO&e#QO&f$aO^&rP~Oc'[O&s'ZO~Ox'_O%^'^O~O&W%aa&X%aai%aa~P6TO&W%ca&X%cai%ca~P6TOSXOU_O_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P'hO!XnO!l![O#R0yO#S0zO#YZO#_0{O&_TO&e'aO&fSO&hPO&i`O&lQO'Y[O'Z]O'paO~Ox'dO&X'dOi'|P~P!#eO^&oay&oa~P%WOx'jO^&oay&oa~O&W!ci&X!cii!ci^!cix!ciy!ci!T!cic!ciT!ci!b!ci~P6TO#o#PO!t#`i!u#`i&W#`i&X#`i&[#`i&]#`i&^#`i&h#`i&s#`i&w#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'R#`i'X#`i'Z#`i'[#`i']#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`i^#`ix#`iy#`i!T#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO'X!`O'[!`O']!`O'^!`O!t#`i!u#`i&W#`i&X#`i&[#`i&]#`i&^#`i&h#`i&s#`i&w#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'R#`i'Z#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO#o#PO&h!aO'X!`O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO!t#`i!u#`i&W#`i&X#`i&[#`i&]#`i&^#`i&s#`i&w#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'R#`i'Z#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO#o#PO&[!bO&h!aO'X!`O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO!t#`i!u#`i&W#`i&X#`i&]#`i&^#`i&s#`i&w#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'R#`i'Z#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO#o#PO&[!bO&h!aO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO!t#`i!u#`i&W#`i&X#`i&]#`i&^#`i&s#`i&w#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'R#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO#o#PO&[!bO&h!aO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO!t#`i!u#`i&W#`i&X#`i&]#`i&^#`i&s#`i&w#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'R#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO#o#PO&[!bO&h!aO&w!dO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO!t#`i!u#`i&W#`i&X#`i&]#`i&^#`i&s#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'R#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO#o#PO&[!bO&h!aO&w!dO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO'd!eO'e!eO!t#`i!u#`i&W#`i&X#`i&]#`i&^#`i&s#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'R#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO!t!fO!u!fO#o#PO&[!bO&]!fO&h!aO&w!dO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO'd!eO'e!eO'f!fO'g!fO'h!fO&W#`i&X#`i&^#`i&s#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'R#`i'i#`i'j#`i'k#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO!t!fO!u!fO#o#PO&[!bO&]!fO&h!aO&w!dO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO'd!eO'e!eO'f!fO'g!fO'h!fO'i!gO&W#`i&X#`i&^#`i&s#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'R#`i'j#`i'k#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO!t!fO!u!fO#o#PO&[!bO&]!fO&h!aO&w!dO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO'd!eO'e!eO'f!fO'g!fO'h!fO'i!gO'j!hO&W#`i&X#`i&^#`i&s#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'R#`i'k#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eOP#kXR#kX!r#kX!t#kX!u#kX!w#kX#o#kX&W#kX&X#kX&[#kX&]#kX&^#kX&s#kX&w#kX&y#kX&z#kX&{#kX&|#kX&}#kX'O#kX'P#kX'Q#kX'R#kX'X#kX'[#kX']#kX'^#kX'_#kX'`#kX'a#kX'b#kX'c#kX'd#kX'e#kX'f#kX'g#kX'h#kX'i#kX'j#kX'k#kXi#kX^#kXx#kXy#kX!T#kXc#kXT#kX!b#kX~P*vO^#vXx#vX~P6TOc'mO~Ox'nO^'mX~O^'pO~O!u'tOx'TX!t'TX!w'TXP'TXR'TX_'TXz'TX#Y'TX#o'TX&W'TX&X'TX&['TX&]'TX&^'TX&h'TX&s'TX&w'TX&y'TX&z'TX&{'TX&|'TX&}'TX'O'TX'P'TX'Q'TX'R'TX'X'TX'Z'TX'['TX']'TX'^'TX'_'TX'`'TX'a'TX'b'TX'c'TX'd'TX'e'TX'f'TX'g'TX'h'TX'i'TX'j'TX'k'TX^'TXy'TX!z'TX!T'TXc'TXi'TXT'TX!b'TX~O!r'sO~P!LkOx'vO!w'xO!t'UX^'UX~O!r'TX~P!LkO^'UP~P>tO!t'|O~O_'}O~O!}(OO~O!](QO~P>tOU%aO&_%aO&e%aO&f%aO~Oy(TO~P6TOc(UOi$OXx$OX&X$OX~P6TOc(UO~O&Y%pOi%wXx%wX&X%wX~P%WOx%rO&X%rOi'nX~Oi(YO~O!w'xOP#niR#ni_#niz#ni!r#ni!t#ni!u#ni#Y#ni#o#ni&W#ni&X#ni&[#ni&]#ni&^#ni&h#ni&s#ni&w#ni&y#ni&z#ni&{#ni&|#ni&}#ni'O#ni'P#ni'Q#ni'R#ni'X#ni'Z#ni'[#ni']#ni'^#ni'_#ni'`#ni'a#ni'b#ni'c#ni'd#ni'e#ni'f#ni'g#ni'h#ni'i#ni'j#ni'k#ni^#nix#niy#ni!T#nic#nii#niT#ni!b#ni~O!]#UO!o#UO&e#QO^'Sa~Ox(]O^'Sa~Oc(_O^!nax!na~O&W!ki&X!ki&^!ki&s!ki&y!ki&z!ki&{!ki&|!ki&}!ki'O!ki'P!ki'Q!ki'R!kii!ki^!kix!kiy!ki!T!kic!kiT!ki!b!ki~P6TOT(aOi(`O~P6TOT(cOi(bO~P6TOe(fOf(fO!V(eO&Y(dO&e(eO&hPO&i`O'paO~O^&gP~P#+QO#o(kO&WYi&XYiiYi~O!}(qO~O$v(tO~O!u&rO&s)OO~Oc)SO&s)RO~Oi)TO~O&s)UO~O!V)VOP|iR|i_|iz|i!r|i!t|i!u|i!w|i#Y|i#o|i&W|i&X|i&[|i&]|i&^|i&h|i&s|i&w|i&y|i&z|i&{|i&||i&}|i'O|i'P|i'Q|i'R|i'X|i'Z|i'[|i']|i'^|i'_|i'`|i'a|i'b|i'c|i'd|i'e|i'f|i'g|i'h|i'i|i'j|i'k|i^|ix|iy|i!T|ic|ii|iT|i!b|i~OU)WO_)ZOe)XOf)XOl)XOpkOqkOr)XO!])bO&_TO&e#QO&fSO&hPO&i`O'paO~Ox)^O&X)^Oi&tP~P#0cO!t#]i!u#]i#o#]i&W#]i&X#]i&[#]i&]#]i&^#]i&h#]i&s#]i&w#]i&y#]i&z#]i&{#]i&|#]i&}#]i'O#]i'P#]i'Q#]i'R#]i'X#]i'Z#]i'[#]i']#]i'^#]i'_#]i'`#]i'a#]i'b#]i'c#]i'd#]i'e#]i'f#]i'g#]i'h#]i'i#]i'j#]i'k#]i^#]ix#]iy#]i!T#]ic#]ii#]iT#]i!b#]i~P@eO!T)fO&e$OO~O!r)hO#o$[a&W$[a&X$[ai$[a~O&_)jO&e)jO&f)jO~O#o(kO$a)lO&WYi&XYiiYi~OU$YO&_$YO&e$YO&f$YO!t'uP~Os)sO!])tO!o)tO&e#QO^'vP~Oc)uO!T'tii'tix'ti&X'ti~O_&sO~O[bO!l*PO!}tO$WcO$XcO$d*QO&Y%pO~Ox){O&X){Oi'wP~P#7WO!T&wO~O!T&wO$q&xO~Oc*UO!T*SO~OU*WO[bO!l*PO!}tO$WcO$XcO$d*QO&_*WO&f*WO~Ox*YO&X*YOi'yP~P#8cO!T&}O~O!T&}O$q&xO~O[bO!l*PO!}tO$WcO$XcO$d*QO~Ox*`O&X*`Oi'{P~P#9lO!T'RO~Ox*eO^&rX~O^*gO~Ox*mO%^*lO~OPtXRtX_tXztX!btX!rtX!ttX!utX!wtX#YtX#otX&[tX&]tX&htX&s!QX&wtX'XtX'ZtX'[tX']tX'^tX'_tX'`tX'atX'btX'ctX'dtX'etX'ftX'gtX'htX'itX'jtX'ktX~O!b*nO~P6TO&s*oO~Oi&UXx&UX&X&UX~P!#eOx'dO&X'dOi'|X~Oi*sO~O^%nax%nay%na~P6TO^&oiy&oi~P%WO&W#ka&X#ka&^#ka&s#ka&y#ka&z#ka&{#ka&|#ka&}#ka'O#ka'P#ka'Q#ka'R#kai#ka^#kax#kay#ka!T#kac#kaT#ka!b#ka~P6TO!]*wO~P%WO!]%^O&Y%YO^'ma~P%WOx*yO^'ma~O^#vax#va~P6TOi*{O~O!t'Ua^'Ua~P>tOx+PO!t'Ua^'Ua~Oy+RO!w'xO!z+SO~O^+TO~O!w'xOx#Pa!t#PaP#PaR#Pa_#Paz#Pa!r#Pa!u#Pa#Y#Pa#o#Pa&W#Pa&X#Pa&[#Pa&]#Pa&^#Pa&h#Pa&s#Pa&w#Pa&y#Pa&z#Pa&{#Pa&|#Pa&}#Pa'O#Pa'P#Pa'Q#Pa'R#Pa'X#Pa'Z#Pa'[#Pa']#Pa'^#Pa'_#Pa'`#Pa'a#Pa'b#Pa'c#Pa'd#Pa'e#Pa'f#Pa'g#Pa'h#Pa'i#Pa'j#Pa'k#Pa^#Pay#Pa!z#Pa!T#Pac#Pai#PaT#Pa!b#Pa~O!]+WO!o+WO^'VP~P>tO_+YO~O!w'xOx#Qa!t#QaP#QaR#Qa_#Qaz#Qa!r#Qa!u#Qa#Y#Qa#o#Qa&W#Qa&X#Qa&[#Qa&]#Qa&^#Qa&h#Qa&s#Qa&w#Qa&y#Qa&z#Qa&{#Qa&|#Qa&}#Qa'O#Qa'P#Qa'Q#Qa'R#Qa'X#Qa'Z#Qa'[#Qa']#Qa'^#Qa'_#Qa'`#Qa'a#Qa'b#Qa'c#Qa'd#Qa'e#Qa'f#Qa'g#Qa'h#Qa'i#Qa'j#Qa'k#Qa^#Qay#Qa!z#Qa!T#Qac#Qai#QaT#Qa!b#Qa~O!r'sOx#Ta!t#Ta!w#TaP#TaR#Ta_#Taz#Ta!u#Ta#Y#Ta#o#Ta&W#Ta&X#Ta&[#Ta&]#Ta&^#Ta&h#Ta&s#Ta&w#Ta&y#Ta&z#Ta&{#Ta&|#Ta&}#Ta'O#Ta'P#Ta'Q#Ta'R#Ta'X#Ta'Z#Ta'[#Ta']#Ta'^#Ta'_#Ta'`#Ta'a#Ta'b#Ta'c#Ta'd#Ta'e#Ta'f#Ta'g#Ta'h#Ta'i#Ta'j#Ta'k#Ta^#Tay#Ta!z#Ta!T#Tac#Tai#TaT#Ta!b#Ta~Ox%rO&X%rOi'na~O!w'xO^!nix!ni~O!]#UO!o#UO&e#QO^'Si~Oi+_O~Oi+`O~Oe+aOf+aO~Oc+bO~Ox+cO^&gX~O^+eO~O#o+gO&WYq&XYqiYq~O#o+gO$a+hO&WYq&XYqiYq~Oc)uO!T'tqi'tqx'tq&X'tq~Oc+tO!T*SO~O&s+yO~O}lO!T#oO~O_,OO}!^X!b!^X&w!^X^!^Xx!^X~Oe,QOf,QO~O^&vP~P#0cO},WO!b,VO&w,TO~Oi%rXx%rX&X%rX~P#0cOx)^O&X)^Oi&tX~Oi,[O~O&W!kq&X!kq&^!kq&s!kq&y!kq&z!kq&{!kq&|!kq&}!kq'O!kq'P!kq'Q!kq'R!kqi!kq^!kqx!kqy!kq!T!kqc!kqT!kq!b!kq~P6TO&_,^O&e,^O&f,^Oi'sP~Oc,dOx$hX!t$hX~Ox,eO!t'uX~O!t,gO~Oc,hO~Ox,iO^'vX~O^,kO~Os,lO&e#QO~O'Z,oO~P>tOc)uO&W$mq&X$mqi$mq~O&Y%pO~P-fOc,rO~Oi&PXx&PX&X&PX~P#7WOx){O&X){Oi'wX~Oi,vO~Ox,wO!w'xO!T$pa~Ox,zO&X,zOi'xP~P#7WOU*WO&_*WO&f*WO~P-fO_-QOi$|Xx$|X&X$|X~Oi&SXx&SX&X&SX~P#8cOx*YO&X*YOi'yX~Oi-VO~Oi&TXx&TX&X&TX~P#9lOx*`O&X*`Oi'{X~Oi-ZO~O!w'xO&W%Sq&X%Sqi%Sq~O_$bO&_$aO&e#QO&f$aO^&ra~Ox-]O^&ra~O&W%Wq&X%Wqi%Wq~P6TO!w'xO&s-_O~O!T#oO~P6TO%^-aO~O!T#oO!fmO!h-gO!j-hO~P*vOx'dO&X'dOi'|a~O&s-jO~O^#vix#vi~P6TO!]%^O&Y%YO^'mi~P%WO!t-mO~O!w'xOx%sa!t%sa^%sa!T%sa~O!t'Ui^'Ui~P>tO!w'xO^'WXx'WX~Ox-oO^'VX~O^-rO~O!w'xOx#Qi!t#QiP#QiR#Qi_#Qiz#Qi!r#Qi!u#Qi#Y#Qi#o#Qi&W#Qi&X#Qi&[#Qi&]#Qi&^#Qi&h#Qi&s#Qi&w#Qi&y#Qi&z#Qi&{#Qi&|#Qi&}#Qi'O#Qi'P#Qi'Q#Qi'R#Qi'X#Qi'Z#Qi'[#Qi']#Qi'^#Qi'_#Qi'`#Qi'a#Qi'b#Qi'c#Qi'd#Qi'e#Qi'f#Qi'g#Qi'h#Qi'i#Qi'j#Qi'k#Qi^#Qiy#Qi!z#Qi!T#Qic#Qii#QiT#Qi!b#Qi~Oi$Oix$Oi&X$Oi~P6TO!]#UO!o#UO&e#QO~O!w'xO^!nqx!nq~Oe-tOf-tO&hPO&i`O'paO~O^&ga~P#+QOx-wO^&ga~Oc)uO!T'tyi'tyx'ty&X'ty~Oc)uO&W$my&X$myi$my~Oc.TO!T*SO~O!w'xO&W%Sy&X%Syi%Sy~O&W%Wy&X%Wyi%Wy~P6TO!w'xO&s.XO~O!T!Oq~P6TOx.ZO^&vX~O^.]O~O}.aO!b.`O&w,TO~Ox)^O&X)^Oi&ta~O#o.dOi$_Xx$_X~Ox.eOi'sX~Oi.gO~O#o.hO&WYy&XYyiYy~OU$YO&_$YO&e$YO&f$YO!t'ua~Ox.kO!t'ua~Os)sO!])tO!o)tO&e#QO^'va~Ox.oO^'va~Oc.qO~O!w'xO!T$la&W$la&X$lai$lax$la~O!].sO~P>tOc.tO~Ox){O&X){Oi'wa~Ox,wO!T$pi~O!T#oOi$xXx$xX&X$xX~Oi&QXx&QX&X&QX~P#7WOx,zO&X,zOi'xX~Oi.yO~Ox,wO!T*SO!w'xO~O_-QOi$|ax$|a&X$|a~O[bO$WcO$XcO&Y%pO^'zP~Ox*YO&X*YOi'ya~Ox*`O&X*`Oi'{a~O_$bO&_$aO&e#QO&f$aO^&ri~O%^/TO~Oi&xXx&xX&X&xX~P']O!b/UO~P6TO^#vqx#vq~P6TO!]%^O&Y%YO~P%WOy/WO~P6TO!]+WO!o+WO^'Va~P>tOx/YO^'Va~O!w'xO^'Wax'Wa~Oc/[Ox!|q!t!|q!w!|qP!|qR!|q_!|qz!|q!r!|q!u!|q#Y!|q#o!|q&W!|q&X!|q&[!|q&]!|q&^!|q&h!|q&s!|q&w!|q&y!|q&z!|q&{!|q&|!|q&}!|q'O!|q'P!|q'Q!|q'R!|q'X!|q'Z!|q'[!|q']!|q'^!|q'_!|q'`!|q'a!|q'b!|q'c!|q'd!|q'e!|q'f!|q'g!|q'h!|q'i!|q'j!|q'k!|q^!|qy!|q!z!|q!T!|qi!|qT!|q!b!|q~O^/]O~Oe/^Of/^O~O^&gi~P#+QO#o/`O&WY!R&XY!RiY!R~Oc)uO!T't!Ri't!Rx't!R&X't!R~Oc)uO&W$m!R&X$m!Ri$m!R~O!w'xO&W%S!R&X%S!Ri%S!R~O^/iO~O^&va~P#0cOx/kO^&va~O!b/oO~P6TO&_/pO&e/pO&f/pO~O&_,^O&e,^O&f,^Oi'sa~Ox/rOi'sa~O!w'xO'_/uOx$hi!t$hi~OU$YO&_$YO&e$YO&f$YO!t'ui~O!w'xO&s/xO^$kix$ki~Os)sO!])tO!o)tO&e#QO^'vi~O!w'xO!T$li&W$li&X$lii$lix$li~O!w'xO&s/}Oi$six$si&X$si^$si~Ox,zO&X,zOi'xa~Ox,wO!T*SO~O[bO$WcO$XcO&Y%pO~Ox0OO^'zX~O^0QO~O&W%W!R&X%W!Ri%W!R~P6TO!b0UO~P6TO!]+WO!o+WO^'Vi~P>tOc0XOx!|y!t!|y!w!|yP!|yR!|y_!|yz!|y!r!|y!u!|y#Y!|y#o!|y&W!|y&X!|y&[!|y&]!|y&^!|y&h!|y&s!|y&w!|y&y!|y&z!|y&{!|y&|!|y&}!|y'O!|y'P!|y'Q!|y'R!|y'X!|y'Z!|y'[!|y']!|y'^!|y'_!|y'`!|y'a!|y'b!|y'c!|y'd!|y'e!|y'f!|y'g!|y'h!|y'i!|y'j!|y'k!|y^!|yy!|y!z!|y!T!|yi!|yT!|y!b!|y~Oc)uO!T't!Zi't!Zx't!Z&X't!Z~O&W%W!Z&X%W!Zi%W!Z~P6TO^&vi~P#0cO!b0_O~P6TO&_,^O&e,^O&f,^Oi'si~O'_/uOx$hq!t$hq~Os)sO!])tO!o)tO&e#QO~O!w'xO&s0eO^$kqx$kq~O!w'xO!T$lq&W$lq&X$lqi$lqx$lq~O!w'xO&s0fOi$sqx$sq&X$sq^$sq~O[bO$WcO$XcO&Y%pO^'za~Ox0iO^'za~O!]+WO!o+WO~P>tO!w'xOx!|!R!t!|!RP!|!RR!|!R_!|!Rz!|!R!r!|!R!u!|!R#Y!|!R#o!|!R&W!|!R&X!|!R&[!|!R&]!|!R&^!|!R&h!|!R&s!|!R&w!|!R&y!|!R&z!|!R&{!|!R&|!|!R&}!|!R'O!|!R'P!|!R'Q!|!R'R!|!R'X!|!R'Z!|!R'[!|!R']!|!R'^!|!R'_!|!R'`!|!R'a!|!R'b!|!R'c!|!R'd!|!R'e!|!R'f!|!R'g!|!R'h!|!R'i!|!R'j!|!R'k!|!R^!|!Ry!|!R!z!|!R!T!|!Rc!|!Ri!|!RT!|!R!b!|!R~O&_,^O&e,^O&f,^O~O!w'xOx%|a!t%|a'_%|a~O^$kyx$ky~P6TOi$syx$sy&X$sy^$sy~P6TO[bO$WcO$XcO&Y%pO^'zi~O!w'xOx!|!Z!t!|!ZP!|!ZR!|!Z_!|!Zz!|!Z!r!|!Z!u!|!Z#Y!|!Z#o!|!Z&W!|!Z&X!|!Z&[!|!Z&]!|!Z&^!|!Z&h!|!Z&s!|!Z&w!|!Z&y!|!Z&z!|!Z&{!|!Z&|!|!Z&}!|!Z'O!|!Z'P!|!Z'Q!|!Z'R!|!Z'X!|!Z'Z!|!Z'[!|!Z']!|!Z'^!|!Z'_!|!Z'`!|!Z'a!|!Z'b!|!Z'c!|!Z'd!|!Z'e!|!Z'f!|!Z'g!|!Z'h!|!Z'i!|!Z'j!|!Z'k!|!Z^!|!Zy!|!Z!z!|!Z!T!|!Zc!|!Zi!|!ZT!|!Z!b!|!Z~O^$k!Rx$k!R~P6TOi$s!Rx$s!R&X$s!R^$s!R~P6TO^!kix!kiy!ki!T!ki&W!ki&X!kic!kii!kiT!ki!b!ki~P']O^!kqx!kqy!kq!T!kq&W!kq&X!kqc!kqi!kqT!kq!b!kq~P']O!b0uO~O!]1ZO~P%WO!f1gO!h%RO!j%SO~P%WO!b0vO~OP!{OR!xO_!vOz!zO!r!uO!t!fO!u!fO!w!}O#Y#OO#o#PO&[!bO&]!fO&h!aO&w!dO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO'd!eO'e!eO'f!fO'g!fO'h!fO'i!gO'j!hO'k!iO~Q!ci#o#PO'X!`O'[!`O']!`O'^!`O^#`ix#`i!t#`i!u#`i&[#`i&]#`i&h#`i&w#`i'Z#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`iy#`i!T#`i&W#`i&X#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO&h!aO'X!`O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO^#`ix#`i!t#`i!u#`i&[#`i&]#`i&w#`i'Z#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`iy#`i!T#`i&W#`i&X#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO&[!bO&h!aO'X!`O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO^#`ix#`i!t#`i!u#`i&]#`i&w#`i'Z#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`iy#`i!T#`i&W#`i&X#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO&[!bO&h!aO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO^#`ix#`i!t#`i!u#`i&]#`i&w#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`iy#`i!T#`i&W#`i&X#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO&[!bO&h!aO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO^#`ix#`i!t#`i!u#`i&]#`i&w#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`iy#`i!T#`i&W#`i&X#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO&[!bO&h!aO&w!dO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO^#`ix#`i!t#`i!u#`i&]#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`iy#`i!T#`i&W#`i&X#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO&[!bO&h!aO&w!dO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO'd!eO'e!eO^#`ix#`i!t#`i!u#`i&]#`i'f#`i'g#`i'h#`i'i#`i'j#`i'k#`iy#`i!T#`i&W#`i&X#`ic#`ii#`iT#`i!b#`i~P@eO!t!fO!u!fO#o#PO&[!bO&]!fO&h!aO&w!dO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO'd!eO'e!eO'f!fO'g!fO'h!fO^#`ix#`i'i#`i'j#`i'k#`iy#`i!T#`i&W#`i&X#`ic#`ii#`iT#`i!b#`i~P@eO!t!fO!u!fO#o#PO&[!bO&]!fO&h!aO&w!dO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO'd!eO'e!eO'f!fO'g!fO'h!fO'i!gO^#`ix#`i'j#`i'k#`iy#`i!T#`i&W#`i&X#`ic#`ii#`iT#`i!b#`i~P@eO!t!fO!u!fO#o#PO&[!bO&]!fO&h!aO&w!dO'X!`O'Z]O'[!`O']!`O'^!`O'_!aO'`!aO'a!aO'b!bO'c!cO'd!eO'e!eO'f!fO'g!fO'h!fO'i!gO'j!hO^#`ix#`i'k#`iy#`i!T#`i&W#`i&X#`ic#`ii#`iT#`i!b#`i~P@eOP#kXR#kX^#kXx#kX!r#kX!t#kX!u#kX!w#kX#o#kX&[#kX&]#kX&w#kX'X#kX'[#kX']#kX'^#kX'_#kX'`#kX'a#kX'b#kX'c#kX'd#kX'e#kX'f#kX'g#kX'h#kX'i#kX'j#kX'k#kXy#kX!T#kX&W#kX&X#kXc#kXi#kXT#kX!b#kX~P%WO^#kax#kay#ka!T#ka&W#ka&X#kac#kai#kaT#ka!b#ka~P6TOWV'['e'd!rf'p&i&le&e~",
  goto: "!EQ'}PPPPPPPPPP(O(UP(mPP(p(s({P)RPP+mPP.iPP.mP0rPPPP.m3R3R.mPPP.m5eP7mP7q8t8tP9SP.mP:X:[:bP:b:l:b:bP:o;W;^P:}P:}P.mP;m={P>T?UP@SPP@}P@S@SP@S@SPP@S@SPP@SPP.mARPARCY.m.mP.mFrHZIpKTLdMqN|!!V!#^!$c!%f!%f!%f.mP.m!%j!%j!%j.m!%m!'X!'a!'g.m!'j.m.m!)U!*p!*v.m.mP!+YP!+^PPPP!+d!+n!+y!,PPP!,X!,hP!-Q!-d!-p!.o!.w!/s!0a!0i(O(OP!1RP!1k!2P(OPP!2e!2z(OP!3W!3g!3m!3t(OP!3z(OP(OP(OP(OP(OPP(O(O(OP(OP(O(OP!4U!4X(O!4_!5Q!5W!5^!5d!5j!5p!5v!6Q!6h!6n!6t!6z!7U!7[!7b!7h!7n!7t!7z!8Q!8[!8f!8l!8v!9Q!9[PPPPPPPPPPP!9h!9qPP!9yPPP!9|PPP!?R!?X!?_!@PP!@S!@V!@gP!@mPPPPPPPPP!AS!AV!C`!Cl!CoPPPPPPPPPPPPPPPPPPP!Cw!C{!DOPPPP!DR!DU!Dh!Dk!Dn!Dq!Dt!Dw!Dz!D}XfOg#o%_{cOdg#o%_&w&}'R)y){*S*V*Y*^*`,z-Q.|0O0i0rR#abR&U#aQ(i&TV-v+c-w/_X(h&T+c-w/_!d^O^gpqr!j!k!l!m!n!o!p!q!r!s!t#V#o#|%Q%_&l*n,V.`/U/o0U0_0u0v0|W(g&T+c-w/_`)Y&j)Z)^,O,T.Z/k0^Q-u+b#q0xUVlmn!O!S!T!_!v!z!{#X#]$j$n%^%r'Z'^'d'j'm'n(U)R)U*l*o*u*w*y+S,W-_-a-j-l.X.a/T/x/}0e0f0x0y0z0{0}1O1P1Q1R1S1T1U1V1W1X1Z1g%U_OUV^glmnpqr!O!S!T!_!j!k!l!m!n!o!p!q!r!s!t!v!z!{#V#X#]#o#|$j$n%Q%^%_%r&l'Z'^'d'j'm'n(U)R)U*l*n*o*u*w*y+S,V,W-_-a-j-l.X.`.a/T/U/o/x/}0U0_0e0f0u0v0x0y0z0{0|0}1O1P1Q1R1S1T1U1V1W1X1Z1gQ$`|Q&e#mQ&q$SW(f&T+c-w/_Q(m&X`)X&j)Z)^,O,T.Z/k0^Q,c)lQ-t+bR-z+hT#Y`#Z%V_OUV^glmnpqr!O!S!T!_!j!k!l!m!n!o!p!q!r!s!t!v!z!{#V#X#]#o#|$j$n%Q%^%_%r&l'Z'^'d'j'm'n(U)R)U*l*n*o*u*w*y+S,V,W-_-a-j-l.X.`.a/T/U/o/x/}0U0_0e0f0u0v0x0y0z0{0|0}1O1P1Q1R1S1T1U1V1W1X1Z1g%U_OUV^glmnpqr!O!S!T!_!j!k!l!m!n!o!p!q!r!s!t!v!z!{#V#X#]#o#|$j$n%Q%^%_%r&l'Z'^'d'j'm'n(U)R)U*l*n*o*u*w*y+S,V,W-_-a-j-l.X.`.a/T/U/o/x/}0U0_0e0f0u0v0x0y0z0{0|0}1O1P1Q1R1S1T1U1V1W1X1Z1ga)X&j)Z)^,O,T.Z/k0^%U_OUV^glmnpqr!O!S!T!_!j!k!l!m!n!o!p!q!r!s!t!v!z!{#V#X#]#o#|$j$n%Q%^%_%r&l'Z'^'d'j'm'n(U)R)U*l*n*o*u*w*y+S,V,W-_-a-j-l.X.`.a/T/U/o/x/}0U0_0e0f0u0v0x0y0z0{0|0}1O1P1Q1R1S1T1U1V1W1X1Z1gQ%W!ua)W&j)Z)^,O,T.Z/k0^%U_OUV^glmnpqr!O!S!T!_!j!k!l!m!n!o!p!q!r!s!t!v!z!{#V#X#]#o#|$j$n%Q%^%_%r&l'Z'^'d'j'm'n(U)R)U*l*n*o*u*w*y+S,V,W-_-a-j-l.X.`.a/T/U/o/x/}0U0_0e0f0u0v0x0y0z0{0|0}1O1P1Q1R1S1T1U1V1W1X1Z1gR+})VT#ul!OW#RX%x(]+]h$c}!P#n#v$b$g'_'h*e*m-]/PQ%{#US'c$j'd`)[&j)Z)^,O,T.Z/k0^W)p&s,i.o/yQ,])bR,m)ti$c}!P#n#v$b$g'_'h*e*m-]/PS#pe,yQ$WuS%}#V0uQ&i#wQ'W$`Q']$eQ)Q&eS)d&l0vQ+})VQ-`*j^-e*n,V.`/U/o0U0_Q/S-bQ0R/RR0k0SR&k#yQ)`&jR,X)^a)[&j)Z)^,O,T.Z/k0^R,P)WWfOg#o%_S%}#V0uS)d&l0v_-e*n,V.`/U/o0U0_X!_W-d0s0tWfOg#o%__-e*n,V.`/U/o0U0_!dYO^gpqr!j!k!l!m!n!o!p!q!r!s!t#V#o#|%Q%_&l*n,V.`/U/o0U0_0u0v0|S#zo1i#p0wUVlmn!O!S!T!_!v!z!{#X#]$j$n%^%r'Z'^'d'j'm'n(U)R)U*l*o*u*w*y+S,W-_-a-j-l.X.a/T/x/}0e0f0x0y0z0{0}1O1P1Q1R1S1T1U1V1W1X1Z1gR1Y![Q#SXV([%x(]+]!p%b!x#P%e%f%g%l%w&x'U'['t'v'}(Q(_)O)S)u*U+P+W+Y+t+y,d,h,o,r,w-o.T.q.s.t/Y/[/u0V0XQ(R%mR*|'s!p%d!x#P%e%f%g%l%w&x'U'['t'v'}(Q(_)O)S)u*U+P+W+Y+t+y,d,h,o,r,w-o.T.q.s.t/Y/[/u0V0XR(S%m!q%h!x#P%e%f%g%l%w&x'U'['t'v'}(Q(_)O)S)u*U+P+W+Y+t+y,d,h,o,r,w-o.T.q.s.t/Y/[/u0V0XT'u%b%d!d^O^gpqr!j!k!l!m!n!o!p!q!r!s!t#V#o#|%Q%_&l*n,V.`/U/o0U0_0u0v0|#q0xUVlmn!O!S!T!_!v!z!{#X#]$j$n%^%r'Z'^'d'j'm'n(U)R)U*l*o*u*w*y+S,W-_-a-j-l.X.a/T/x/}0e0f0x0y0z0{0}1O1P1Q1R1S1T1U1V1W1X1Z1g!d^O^gpqr!j!k!l!m!n!o!p!q!r!s!t#V#o#|%Q%_&l*n,V.`/U/o0U0_0u0v0|n!mW$w$x$y$z${$|%O%|'l)c-d0s0t1[#p0xUVlmn!O!S!T!_!v!z!{#X#]$j$n%^%r'Z'^'d'j'm'n(U)R)U*l*o*u*w*y+S,W-_-a-j-l.X.a/T/x/}0e0f0x0y0z0{0}1O1P1Q1R1S1T1U1V1W1X1Z1g!{1Q!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*h*j*v+[+z+|-b-i-k-n.c/Q/R/V/h/n0S0d0g0p0q1`1a1b1c1d1e1f1ht!jW$t$u$v$w$x$y$z${$|%O%|'l)c-d0s0t1[#R0}!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*h*j*v+[+z+|-b-i-k-n.c/Q/R/V/h/n0S0d0g0p0q1]1^1_1`1a1b1c1d1e1f1hr!kW$u$v$w$x$y$z${$|%O%|'l)c-d0s0t1[#P1O!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*h*j*v+[+z+|-b-i-k-n.c/Q/R/V/h/n0S0d0g0p0q1^1_1`1a1b1c1d1e1f1hp!lW$v$w$x$y$z${$|%O%|'l)c-d0s0t1[!}1P!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*h*j*v+[+z+|-b-i-k-n.c/Q/R/V/h/n0S0d0g0p0q1_1`1a1b1c1d1e1f1hl!nW$x$y$z${$|%O%|'l)c-d0s0t1[!y1R!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*h*j*v+[+z+|-b-i-k-n.c/Q/R/V/h/n0S0d0g0p0q1a1b1c1d1e1f1hj!oW$y$z${$|%O%|'l)c-d0s0t1[!w1S!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*h*j*v+[+z+|-b-i-k-n.c/Q/R/V/h/n0S0d0g0p0q1b1c1d1e1f1hh!pW$z${$|%O%|'l)c-d0s0t1[!u1T!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*h*j*v+[+z+|-b-i-k-n.c/Q/R/V/h/n0S0d0g0p0q1c1d1e1f1hf!qW${$|%O%|'l)c-d0s0t1[!s1U!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*h*j*v+[+z+|-b-i-k-n.c/Q/R/V/h/n0S0d0g0p0q1d1e1f1hd!rW$|%O%|'l)c-d0s0t1[!q1V!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*h*j*v+[+z+|-b-i-k-n.c/Q/R/V/h/n0S0d0g0p0q1e1f1hb!sW%O%|'l)c-d0s0t1[!o1W!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*h*j*v+[+z+|-b-i-k-n.c/Q/R/V/h/n0S0d0g0p0q1f1h`!tW%|'l)c-d0s0t1[!m1X!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*h*j*v+[+z+|-b-i-k-n.c/Q/R/V/h/n0S0d0g0p0q1hT$}!t1XR%W!u$R!wW!Y#W#t#x#y#{#}$h$i$r$s$t$u$v$w$x$y$z${$|%O%X%n%o%|&O&R&m'b'i'l'q)c*h*j*v+[+z+|-b-d-i-k-n.c/Q/R/V/h/n0S0d0g0p0q0s0t1[1]1^1_1`1a1b1c1d1e1f1hQ%[!vV*x'n*y-lX%Z!v'n*y-lR%`!w$R!yW!Y#W#t#x#y#{#}$h$i$r$s$t$u$v$w$x$y$z${$|%O%X%n%o%|&O&R&m'b'i'l'q)c*h*j*v+[+z+|-b-d-i-k-n.c/Q/R/V/h/n0S0d0g0p0q0s0t1[1]1^1_1`1a1b1c1d1e1f1h$R!|W!Y#W#t#x#y#{#}$h$i$r$s$t$u$v$w$x$y$z${$|%O%X%n%o%|&O&R&m'b'i'l'q)c*h*j*v+[+z+|-b-d-i-k-n.c/Q/R/V/h/n0S0d0g0p0q0s0t1[1]1^1_1`1a1b1c1d1e1f1hQ%t!{R(V%rS%q!{%r`)z&w){*S,z-Q0O0i0rT,q)y.|T#^a#_X(f&T+c-w/_Q$QsS&V#c$RR(l&WW$Ps#c$R&WV)e&n)h,bQ)g&nR,a)hQ,_)fV/q.e/r0aQ)k&pQ+f(kQ-y+gQ/t.hR0Y/`WfOg#o%_Q)}&wQ*[&}Q,s){Q,|*SQ-S*YR.v,zQ$VtQ&Y#dQ&v$XQ(p&ZQ(r&]R+l(qQ$VtQ&Y#dQ(p&ZR+l(qQ&u$VQ&{$ZQ'Q$]Q'T$^Q'V$_Q(o&YQ(w&`Q({&bQ(}&cQ)P&dQ)x&vQ+k(pQ+n(rQ+q(sR-}+lQ)n&rV.j,e.k/wQ$ZwQ$]yQ$^zQ$_{Q&`#hQ&b#jQ&c#kQ&d#lQ&|$[Q(s&^Q(x&aW)m&r,e.k/wR+r(tQ&t$VS(n&Y&uQ)w&vS+j(o(pS+m(r)xS-|+k+lQ.P+nR/b-}Q)q&sV.n,i.o/yQ)v&tQ+i(nQ,p)wQ-{+jQ.O+mQ/a-|Q/c.PR0Z/bQ&z$ZQ'P$]S(v&`&{S(z&b'QS+p(s(wQ+v({R.R+qQ&y$ZU(u&`&z&{U+o(s(v(wS.Q+p+qR/d.RQ)}&wQ,s){Q,|*SQ.v,zQ.}-QV0h0O0i0rQ*T&|Q+s(xS.S+r-OS/g.U.zS0]/e/fR0n0[Q*b'RQ,|*SQ-W*`R.v,zQ'O$]U(y&b'P'QS+u(z({R.V+vQ*[&}R-S*YS*X&}*YR-P*VQ-R*XR.{-PQ'S$^S(|&c'TR+w(}R$k!UQ'f$jR*p'dWdOg#o%_Y#bd)y*V*^.|W)y&w){*S,zS*V&}*YS*^'R*`X.|-Q0O0i0rQ#Z`R&P#ZQ!WQR$l!WQ$o!YR'k$oQ*f'XR-^*fQ.[,RR/l.[Q,U)]R._,UQ)_&jS,Y)_,ZR,Z)`Q'w%cY+Q'w,x.z/f0[Q,x*RQ.z-OQ/f.UR0[/eQ-p+VR/Z-pQ%y#SR(^%yQ'o%[R*z'oQ%s!{S(W%s(XR(X%tQ#_aR&S#_Q+d(iR-x+dQ&o$PR)i&oQ.f,_R/s.fQ/v.iR0c/vQ,f)nR.l,fQ,j)qR.p,jQ)|&wS,t)|,uR,u)}Q,{*SS.w,{.xR.x,|Q0P.}R0j0PQ*Z&}S-T*Z-UR-U*[Q*a'RS-X*a-YR-Y*bQ'e$jS*q'e*rR*r'fUhO#o%_S#rh#sR#siQjOQ&g#oR'r%_UiO#o%_R#qgR(j&TWWOg#o%_S!YUVS#W^0xS#tl!OQ#xmQ#ynW#{pq0y0zS#}r0{Q$h!SQ$i!TQ$r!_S$s!j0}Q$t!kQ$u!lQ$v!mQ$w!nQ$x!oQ$y!pQ$z!qQ${!rQ$|!sQ%O!tW%X!v'n*y-lQ%n!zS%o!{%rQ%|#VQ&O#XQ&R#]S&m#|1ZS'b$j'dU'i$n'j*uQ'l%QQ'q%^Q)c&lQ*h'ZQ*j'^Q*v'mQ+[(UQ+z)RQ+|)UQ-b*l^-d*n,V.`/U/o0U0_Q-i*oQ-k*wQ-n+SQ.c,WQ/Q-_Q/R-aQ/V-jQ/h.XQ/n.aQ0S/TQ0d/xQ0g/}Q0p0eQ0q0fQ0s0uQ0t0vQ1[0|Q1]1OQ1^1PQ1_1QQ1`1RQ1a1SQ1b1TQ1c1UQ1d1VQ1e1WQ1f1XR1h1gQ!ZUR!]VQ#wlR$e!OQ$d}Q$f!PQ&f#nQ&h#vQ'X$bQ'`$gQ*k'_Q*t'hU-[*e-]/PR-c*mR'Y$bR)a&jS)]&j)^S,R)Z,OQ.^,TV/j.Z/k0^Q,S)ZR.Y,OQ-f*nQ.b,VQ/m.`Q0T/UQ0`/oQ0l0UR0o0_R#TXW%c!x%f't+YQ%v#PQ'y%eQ'{%gQ(P%lQ(Z%wQ*R&xQ*d'UQ*i'[U+O'v+P,wW+U'}-o/Y0VQ+Z(QQ+^(_Q+x)OQ+{)SQ,n)uQ-O*UQ-q+WQ.U+tQ.W+yQ.i,dQ.m,hQ.r,oQ.u,rQ/e.TQ/z.qQ/{.sQ/|.tQ0W/[Q0b/uR0m0XQ%i!xQ'z%fQ*}'tR-s+YR+X'}Q+V'}V/X-o/Y0VT%P!t1XR%]!vR%u!{R,`)f`eOg#o%_&w&}){*YS*_'R*`T,y*S,zR)o&rR)r&sR*O&wR,}*SR*]&}R/O-QR*c'RR'g$j",
  nodeNames: "\u26A0 { { < ( FormatSpec None LineComment DocComment Program ImportDeclaration Attribute @ AttributeName ) ( AttributeArgs AttributeArg ArgumentName : ArithOp Integer Float String Escape } Interpolation { Char CString Escape Boolean true false null self VariableName TypeName ConstName ParenthesizedExpression , ] [ ListExpression IfExpression if LetCondition const VariableDefinition ConstDefinition TupleBinding { Block else MatchExpression match MatchBody MatchArm BindingPattern mut VariantPattern PatternArgs LiteralPattern TuplePattern => AssignStatement AssignOp ReturnStatement return BreakStatement break ContinueStatement continue ClosureExpression async ClosureParams ClosureParam own TypeName QualifiedType . GenericType > < TypeArgs ? OptionalType ArrayType ; TupleType FunctionType fn extern PointerType HandleType shared weak AnyType any void UnaryExpression LogicOp ! BitOp BitOp HandleExpression AwaitExpression await BinaryExpression ArithOp ArithOp BitOp BitOp BitOp RangeOp CompareOp LogicOp LogicOp LogicOp ReturnStatement BreakStatement ContinueStatement CastExpression as MemberExpression PropertyName TupleIndex DerefOp CallExpression ArgList Argument ArgumentName Block GenericExpression TypeArgs IndexExpression StructLiteral StructLiteralBody Entry FieldName TryExpression UnwrapExpression Escape Interpolation { AttributeWord pub export import pkg ImportPath Namespace ImportList ImportName c link ImportAlias FunctionDeclaration unsafe FunctionName ConstructorName TypeParams TypeParam TypeDefinition ParamList Param ReturnType ExternDeclaration StructDeclaration struct Implements implements StructBody FieldDeclaration ObjcClassDeclaration objc class ObjcClassBody FunctionSignature EnumDeclaration enum EnumBody Variant VariantName VariantFields InterfaceDeclaration interface InterfaceBody TypeAlias type TestDeclaration test VariableDeclaration var WhileStatement while ForStatement for in BreakStatement ContinueStatement AssertStatement assert DeferStatement defer UnsafeBlock SelectStatement select SelectBody SelectArm ExpressionStatement",
  maxTerm: 320,
  context: trackContext,
  nodeProps: [
    ["openedBy", 14, "(", 25, "{", 41, "[", 82, "<"],
    ["closedBy", 15, ")", 42, "]", 51, "}", 83, ">"]
  ],
  skippedNodes: [0, 7, 8],
  repeatNodeCount: 27,
  tokenData: "3a~RvXY#iYZ#w]^#ipq#iqr#|rs$Zuv$nvw${wx%bxy'kyz'pz{'u{|([|}(q}!O(v!O!P)]!P!Q)r!Q!R+s!R![-n![!]/O!]!^/T!^!_/Y!_!`/w!`!a0^!a!b0c!b!c0p!c!}0u!}#O1W#P#Q1]#Q#R1b#R#S1o#T#V1o#V#W2Q#W#o1o#o#p2k#p#q2p#q#r3V#r#s3[~#nR&a~XY#i]^#ipq#i~#|O&b~~$RP#Y~!_!`$U~$ZO'g~~$`P&i~rs$c~$fPrs$i~$nO'p~~$sP']~!_!`$v~${O&}~~%QQ'Z~vw%W!_!`%]~%]O'i~~%bO'O~~%eVOY%zZw%zx#O%z#O#P&V#P;'S%z;'S;=`'e<%lO%z~%}Pwx&Q~&VOl~~&YUOY%zZ#i%z#i#j&l#j;'S%z;'S;=`'e<%lO%z~&oQwx&Q#o#p&u~&xVOY&uZw&ux#q&u#q#r%z#r;'S&u;'S;=`'_<%lO&u~'bP;=`<%l&u~'hP;=`<%l%z~'pO_~~'uO^~~'zQ'X~uv(Q!_!`(V~(VO'^~~([O&{~~(aQ'_~uv(g!_!`(l~(lO'`~~(qO&y~~(vOx~~({Q&h~uv)R!_!`)W~)WO'a~~)]O&z~~)bP!r~!O!P)e~)jP'd~!_!`)m~)rO'e~~)wQ'[~!P!Q)}!_!`+n~*SWV~OY*lZq*lqr+Tr!P*l!P!Q+T!Q;'S*l;'S;=`*}<%lO*l~*qSV~OY*lZ;'S*l;'S;=`*}<%lO*l~+QP;=`<%l*l~+[SW~V~OY+TZ;'S+T;'S;=`+h<%lO+T~+kP;=`<%l+T~+sO&|~~+xZe~!O!P,k!Q![-n!d!e.S!g!h-S!q!r.b!z!{.m#R#S-n#U#V.S#X#Y-S#c#d.b#l#m.m~,nP!Q![,q~,vSf~!Q![,q!g!h-S#R#S,q#X#Y-S~-VR{|-`}!O-`!Q![-f~-cP!Q![-f~-kPf~!Q![-f~-sTe~!O!P,k!Q![-n!g!h-S#R#S-n#X#Y-S~.XRe~!Q!R.S!R!S.S#R#S.S~.gQe~!Q!Y.b#R#S.b~.rSe~!Q![.m!c!i.m#R#S.m#T#Z.m~/TOc~~/YO!z~~/_Q!u~!^!_/e!_!`/r~/jP'b~!_!`/m~/rO'R~~/wO'h~~/|Q&s~!_!`0S!`!a0X~0XO'f~~0^O!b~~0cO!t~~0hP!w~!a!b0k~0pO'k~~0uO[~~0zS&f~!Q![0u!c!}0u#R#S0u#T#o0u~1]Oz~~1bOy~~1gP'c~!_!`1j~1oO'Q~~1tS&e~!Q![1o!c!}1o#R#S1o#T#o1o~2VT&e~rs2f!Q![1o!c!}1o#R#S1o#T#o1o~2kO&l~~2pO!T~~2uQ&w~!_!`2{#p#q3Q~3QO'P~~3VO'j~~3[Oi~~3aO'Y~",
  tokenizers: [uniTokens, 3, new import_lr2.LocalTokenGroup("#P~RRrs[#O#Pa#o#p!y~aO'o~~dUOYvZ#iv#i#j{#j;'Sv;'S;=`!s<%lOv~{Oh~~!QPh~#o#p!T~!WVOY!TZr!Ts#q!T#q#rv#r;'S!T;'S;=`!m<%lO!T~!pP;=`<%l!T~!vP;=`<%lv~#OOk~~", 92, 256), new import_lr2.LocalTokenGroup("#]~RRrs[#O#Pm#o#p#V~_Prsb~ePrsh~mO'r~~pUOY!SZ#i!S#i#j!X#j;'S!S;'S;=`#P<%lO!S~!XO$S~~!^P$S~#o#p!a~!dVOY!aZr!as#q!a#q#r!S#r;'S!a;'S;=`!y<%lO!a~!|P;=`<%l!a~#SP;=`<%l!S~#[O$U~~", 104, 309), new import_lr2.LocalTokenGroup("y~RQrsX#O#P^~^O&n~~aSOYmZ;'Sm;'S;=`r<%lOm~rOn~~uP;=`<%lm~", 40, 259)],
  topRules: { "Program": [0, 9] },
  specialized: [{ term: 252, get: (value, stack) => specializeCap(value, stack) << 1, external: specializeCap }, { term: 251, get: (value) => spec_identifier[value] || -1 }],
  tokenPrec: 10327
});

// src/highlight.js
var import_highlight = require("@lezer/highlight");
var uniHighlighting = (0, import_highlight.styleTags)({
  "if else match select while for in break continue return await defer": import_highlight.tags.controlKeyword,
  "fn struct enum interface type const var test extern objc class": import_highlight.tags.definitionKeyword,
  "import pkg c link": import_highlight.tags.moduleKeyword,
  "pub export mut own shared weak unsafe async any implements": import_highlight.tags.modifier,
  "as assert": import_highlight.tags.operatorKeyword,
  "void": import_highlight.tags.standard(import_highlight.tags.typeName),
  self: import_highlight.tags.self,
  null: import_highlight.tags.null,
  None: import_highlight.tags.atom,
  "true false": import_highlight.tags.bool,
  LineComment: import_highlight.tags.lineComment,
  DocComment: import_highlight.tags.docComment,
  "String CString": import_highlight.tags.string,
  Char: import_highlight.tags.character,
  Escape: import_highlight.tags.escape,
  FormatSpec: import_highlight.tags.special(import_highlight.tags.string),
  "Interpolation/{ Interpolation/}": import_highlight.tags.special(import_highlight.tags.brace),
  Integer: import_highlight.tags.integer,
  Float: import_highlight.tags.float,
  VariableName: import_highlight.tags.variableName,
  VariableDefinition: import_highlight.tags.definition(import_highlight.tags.variableName),
  ConstName: import_highlight.tags.constant(import_highlight.tags.variableName),
  ConstDefinition: import_highlight.tags.definition(import_highlight.tags.constant(import_highlight.tags.variableName)),
  ImportAlias: import_highlight.tags.definition(import_highlight.tags.variableName),
  "CallExpression/VariableName": import_highlight.tags.function(import_highlight.tags.variableName),
  "CallExpression/MemberExpression/PropertyName": import_highlight.tags.function(import_highlight.tags.propertyName),
  FunctionName: import_highlight.tags.function(import_highlight.tags.definition(import_highlight.tags.variableName)),
  PropertyName: import_highlight.tags.propertyName,
  TupleIndex: import_highlight.tags.propertyName,
  FieldName: import_highlight.tags.propertyName,
  "FieldDeclaration/FieldName": import_highlight.tags.definition(import_highlight.tags.propertyName),
  ArgumentName: import_highlight.tags.labelName,
  TypeName: import_highlight.tags.typeName,
  // A PascalCase name alone where only a value can go is a variant or a
  // constructor of the type expected there: `align: Center`, `return Sent`,
  // `== Sending`, `[Info, Warning]`, a line of a children block.
  "Argument/TypeName ReturnStatement/TypeName BinaryExpression/TypeName ListExpression/TypeName Entry/TypeName MatchArm/TypeName ExpressionStatement/TypeName": import_highlight.tags.atom,
  // `Text("Hi")`, `Seconds(5)`, `Some(x)`: a call of a variant or constructor.
  "CallExpression/TypeName": import_highlight.tags.function(import_highlight.tags.typeName),
  ConstructorName: import_highlight.tags.function(import_highlight.tags.definition(import_highlight.tags.typeName)),
  TypeDefinition: import_highlight.tags.definition(import_highlight.tags.typeName),
  VariantName: import_highlight.tags.definition(import_highlight.tags.typeName),
  Namespace: import_highlight.tags.namespace,
  "Attribute/@ AttributeName": import_highlight.tags.annotation,
  ArithOp: import_highlight.tags.arithmeticOperator,
  LogicOp: import_highlight.tags.logicOperator,
  BitOp: import_highlight.tags.bitwiseOperator,
  CompareOp: import_highlight.tags.compareOperator,
  AssignOp: import_highlight.tags.definitionOperator,
  "RangeOp DerefOp": import_highlight.tags.operator,
  '"=>" "?" "!"': import_highlight.tags.punctuation,
  ". : ;": import_highlight.tags.punctuation,
  ",": import_highlight.tags.separator,
  "( )": import_highlight.tags.paren,
  "[ ]": import_highlight.tags.squareBracket,
  "{ }": import_highlight.tags.brace,
  "< >": import_highlight.tags.angleBracket
});

// src/index.js
var import_language2 = require("@codemirror/language");

// src/complete.js
var import_language = require("@codemirror/language");
var import_autocomplete = require("@codemirror/autocomplete");
var keywords = [
  "any",
  "as",
  "assert",
  "async",
  "await",
  "break",
  "const",
  "continue",
  "defer",
  "else",
  "enum",
  "export",
  "extern",
  "false",
  "fn",
  "for",
  "if",
  "implements",
  "import",
  "in",
  "interface",
  "match",
  "mut",
  "null",
  "own",
  "pub",
  "return",
  "select",
  "self",
  "shared",
  "struct",
  "test",
  "true",
  "type",
  "unsafe",
  "var",
  "void",
  "weak",
  "while"
];
var types = [
  "i8",
  "i16",
  "i32",
  "i64",
  "u8",
  "u16",
  "u32",
  "u64",
  "f32",
  "f64",
  "bool",
  "char",
  "str",
  "String",
  "List",
  "Map",
  "Set",
  "Box",
  "Result",
  "Task",
  "Mutex",
  "Channel",
  "Error",
  "Arena"
];
var values = ["None", "Some", "Ok", "Err"];
var uniKeywords = keywords.map((label) => ({ label, type: "keyword" })).concat(types.map((label) => ({ label, type: "type" }))).concat(values.map((label) => ({ label, type: "constant" })));
var uniSnippets = [
  (0, import_autocomplete.snippetCompletion)("fn ${name}(${params}) {\n	${}\n}", { label: "fn", detail: "function", type: "keyword" }),
  (0, import_autocomplete.snippetCompletion)("fn main() {\n	${}\n}", { label: "main", detail: "fn main()", type: "function" }),
  (0, import_autocomplete.snippetCompletion)("struct ${Name} {\n	${field}: ${Type}\n}", { label: "struct", detail: "declaration", type: "keyword" }),
  (0, import_autocomplete.snippetCompletion)("enum ${Name} {\n	${Variant}\n}", { label: "enum", detail: "declaration", type: "keyword" }),
  (0, import_autocomplete.snippetCompletion)("interface ${Name} {\n	fn ${method}(self)\n}", { label: "interface", detail: "declaration", type: "keyword" }),
  (0, import_autocomplete.snippetCompletion)('test "${name}" {\n	${}\n}', { label: "test", detail: "block", type: "keyword" }),
  (0, import_autocomplete.snippetCompletion)("if ${condition} {\n	${}\n}", { label: "if", detail: "block", type: "keyword" }),
  (0, import_autocomplete.snippetCompletion)("if ${condition} {\n	${}\n} else {\n	${}\n}", { label: "if", detail: "/ else block", type: "keyword" }),
  (0, import_autocomplete.snippetCompletion)("if const ${name} = ${value} {\n	${}\n}", { label: "if const", detail: "unwrap an optional", type: "keyword" }),
  (0, import_autocomplete.snippetCompletion)("for ${item} in ${items} {\n	${}\n}", { label: "for", detail: "loop", type: "keyword" }),
  (0, import_autocomplete.snippetCompletion)("while ${condition} {\n	${}\n}", { label: "while", detail: "loop", type: "keyword" }),
  (0, import_autocomplete.snippetCompletion)("match ${value} {\n	${pattern} => ${result}\n}", { label: "match", detail: "expression", type: "keyword" }),
  (0, import_autocomplete.snippetCompletion)("import ${module}", { label: "import", detail: "module", type: "keyword" })
];
var definitions = {
  VariableDefinition: "variable",
  ConstDefinition: "constant",
  FunctionName: "function",
  TypeDefinition: "type",
  VariantName: "enum",
  ImportAlias: "namespace"
};
var noCompletion = ["String", "CString", "Char", "LineComment", "DocComment"];
function localNames(context) {
  let word = context.matchBefore(/\w+/);
  if (!word && !context.explicit) return null;
  let tree = (0, import_language.syntaxTree)(context.state), doc = context.state.doc;
  let before = tree.resolveInner(context.pos, -1);
  if (before.name == "." || before.name == "PropertyName") return null;
  let seen = /* @__PURE__ */ new Set(), options = [];
  tree.iterate({
    enter(node) {
      let type = definitions[node.name];
      if (!type || options.length >= 500) return;
      if (word && node.from == word.from) return;
      let label = doc.sliceString(node.from, node.to);
      if (label == "_" || seen.has(label)) return;
      seen.add(label);
      options.push({ label, type });
    }
  });
  return { from: word ? word.from : context.pos, options, validFor: /^\w*$/ };
}
var uniLocalCompletion = (0, import_autocomplete.ifNotIn)(noCompletion, localNames);
var uniKeywordCompletion = (0, import_autocomplete.ifNotIn)(noCompletion.concat(["PropertyName"]), (0, import_autocomplete.completeFromList)(uniSnippets.concat(uniKeywords)));

// src/index.js
var braces = (0, import_language2.delimitedIndent)({ closing: "}" });
var parens = (0, import_language2.delimitedIndent)({ closing: ")", align: false });
var brackets = (0, import_language2.delimitedIndent)({ closing: "]", align: false });
var continued = (0, import_language2.continuedIndent)({ except: /^\s*(\}|else\b)/ });
var uniLanguage = import_language2.LRLanguage.define({
  name: "uni",
  parser: parser.configure({
    props: [
      uniHighlighting,
      import_language2.indentNodeProp.add({
        "Block StructBody ObjcClassBody EnumBody InterfaceBody MatchBody StructLiteralBody ImportList": braces,
        "ArgList ParamList ClosureParams ParenthesizedExpression VariantFields PatternArgs TupleType TuplePattern TupleBinding": parens,
        "ListExpression ArrayType": brackets,
        "VariableDeclaration AssignStatement ExpressionStatement ReturnStatement AssertStatement DeferStatement": continued
      }),
      import_language2.foldNodeProp.add({
        "Block StructBody ObjcClassBody EnumBody InterfaceBody MatchBody StructLiteralBody ImportList ListExpression ArgList": import_language2.foldInside
      })
    ]
  }),
  languageData: {
    commentTokens: { line: "//" },
    closeBrackets: { brackets: ["(", "[", "{", '"', "'"] },
    indentOnInput: /^\s*(?:[\}\]\)]|else)$/,
    wordChars: "_"
  }
});
function uni() {
  return new import_language2.LanguageSupport(uniLanguage, [
    uniLanguage.data.of({ autocomplete: uniKeywordCompletion }),
    uniLanguage.data.of({ autocomplete: uniLocalCompletion })
  ]);
}
