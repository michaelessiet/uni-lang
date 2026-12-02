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
var newline = 231;
var fieldName = 232;
var memberKw = 233;
var structBrace = 1;
var blockBrace = 2;
var genericOpen = 3;
var closureOpen = 4;
var FormatSpec = 5;
var shiftRight = 234;
var greaterEqual = 235;
var shiftRightAssign = 236;
var constIdent = 237;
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
var _while = 189;
var _for = 191;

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
        if (first < 65 || first > 90) return;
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
var spec_identifier = { __proto__: null, true: 64, false: 66, null: 68, self: 70, if: 90, const: 94, else: 106, match: 110, mut: 118, return: 136, break: 140, continue: 144, async: 148, fn: 180, shared: 186, weak: 188, any: 192, void: 194, await: 210, as: 242, pub: 286, export: 288, import: 290, pkg: 293, c: 303, link: 305, unsafe: 310, own: 324, extern: 330, struct: 334, implements: 338, enum: 346, interface: 358, type: 366, test: 370, var: 374, while: 378, for: 382, in: 384, assert: 392, defer: 396, select: 403 };
var parser = import_lr2.LRParser.deserialize({
  version: 14,
  states: "!IfO$qQROOOOQP'#Cp'#CpO$xO`O'#CyOOQP'#DQ'#DQOOQP'#DR'#DROOQP'#DS'#DSO&zQRO'#DTO'RQRO'#DXO*RQRO'#GpO*`QQO'#DyO*hQQO'#DwOOQP'#Ec'#EcOOQP'#Ee'#EeOOQP'#Ef'#EfO%TQRO'#EbOOQP'#Ho'#HoO*mOSO'#CsO*{OWO'#CsO+ZQRO'#CgOOQP'#Gq'#GqO+zQQO'#CfO,nQQO'#FlOOQP'#Hh'#HhO0RQRO'#HZO0`QRO'#HgO0`QRO'#HgQOQQOOOOQP'#C{'#C{O0kQRO'#DYO0rQRO'#DqO%TQRO'#DdO1SQRO'#DwO1[QRO'#EgO%TQRO'#EgO%TQRO'#EhO1cQQO'#CfO1nQRO'#IvO1vQQO'#GkO2RQQO'#FvO2WQQO'#FxO2WQQO'#GOO2WQQO'#GUO2WQQO'#GYO2fQQO'#G[O2nQQO'#G^O0kQRO'#G`O2|QQO'#GbOOQP'#Ge'#GeOOQP'#Gf'#GfO%TQRO'#GgO%TQRO'#GiO3_QQO'#GlOOOO'#Gs'#GsO3dO`O,59eOOQP,59e,59eO5uQRO'#HsO6SQQO,59oO6XQRO'#DwO6^QQO,59sOOQP'#Dp'#DpO%TQRO,5:ZOOQP'#Ek'#EkOOQP'#El'#ElOOQP'#Em'#EmOOQP'#En'#EnOOQP'#Eo'#EoOOQP'#Ep'#EpOOQP'#Eq'#EqOOQP'#Er'#ErOOQP'#Es'#EsOOQP'#Et'#EtO%TQRO,5;UO%TQRO,5;UO%TQRO,5;UO%TQRO,5;UO%TQRO,5;UO%TQRO,5;UO%TQRO,5;UO%TQRO,5;UO%TQRO,5;UO%TQRO,5;UO6cQRO,5;UO6pQRO,5;fO7XQRO'#FPO7fQRO,5;jO;QQQO'#FUOOQP,5;o,5;oO%TQRO,5;qO;{QRO'#FXOOQP,5;r,5;rOOQP,5;v,5;vOOQP,5;w,5;wO<]QQO,5;dOOQO'#D^'#D^O=TQQO'#DzO=`QQO'#IWO=hQQO,5:eO=mQRO,5:cO>]QRO,5:|O%TQRO'#CvOOOO'#Gr'#GrOAaOSO,59_OOQP,59_,59_O%TQRO'#F_OOOO'#G}'#G}OAoOWO,59_OOQP'#Ci'#CiOA}QRO,59ROOQP-E:o-E:oOCbQQO,59QO1nQRO,5?bOCmQQO,5?bOCrQQO,5?bOCzQQO,5<bO2WQQO,5<dO2WQQO,5<jO2WQQO,5<pO2WQQO,5<tO2fQQO,5<vO2nQQO,5<xODPQRO'#DbOOQP,5<W,5<WOOQP,5=u,5=uOOQP-E;X-E;XODWQRO,5>RODcQRO'#HtOOQO'#Ht'#HtO2nQQO'#D[O,nQQO,59tODjQRO,5:]ODzQRO,5:OOERQQO,5:cOEWQRO,5;RO%TQRO,5;ROH[QRO,5;SOOQP'#Ff'#FfOK`QRO'#FeOKqQRO,59QO1iQQO,59QO2fQQO,59QOOQO'#Fn'#FnOLPQQO,5?bOOQP,5=V,5=VO1nQRO,5<bOOQO'#Fq'#FqOLXQQO,5<dOLdQQO,5<jOLoQQO,5<pOLwQQO,5<tO,nQQO,5<vOOQO'#D_'#D_OMPQQO'#D`OOQO'#Hu'#HuOMbQQO,5<xO,nQQO,5<zOMjQQO,5<|O2nQQO,5<|OMrQRO,5=RONPQRO,5=TO!!WQRO'#GnOOQP,5=W,5=WOOOO-E:q-E:qOOQP1G/P1G/PO!!eQRO,5>_O!!oQQO,5>_OOQP1G/Z1G/ZOOQP1G/_1G/_O!!zQRO1G/uO!#[QRO1G0pO!&`QRO1G0pO!)dQRO1G0pO!,hQRO1G0pO!/lQRO1G0pO!2pQRO1G0pO!5tQRO1G0pO!8xQRO1G0pO!;|QRO1G0pO!?QQRO1G0pOOQP'#In'#InO!BUQRO1G0pOOQP1G0p1G0pO!EYQRO'#EuOOQP'#Ev'#EvOOQP'#Ew'#EwOOQP'#E{'#E{OOQP'#E|'#E|OOQP'#E}'#E}OOQP1G1Q1G1QO!HdQRO'#FQOOQO'#FR'#FRO!HnQQO'#FQO!HsQQO'#IoO!H{QQO,5;kO%TQRO'#FQODPQRO'#FSOOQP1G1U1G1UOOQP'#D{'#D{O!LiQRO'#IXO!LpQQO'#IYO!MOQRO'#IXO<]QQO'#EUO!MVQQO'#EWO<]QQO'#EZOOQP'#IX'#IXO!M^QQO,5;pO!McQQO'#EXO!MhQQO'#E[O!MoQQO'#E_O!M}QRO1G1]O!NUQRO'#FYOOQO'#FZ'#FZO!NfQQO'#FYO!NkQRO'#G|O!N{QRO'#IpO!N{QRO'#IpO# WQQO,5;sO# ]QRO1G1OO<]QQO,5:fO#$tQQO,5>rO#$|QQO,5>rOOQO1G0P1G0PO#%UQRO1G/}OOQP1G/}1G/}O#&kQRO,59bOOOO-E:p-E:pOOQP1G.y1G.yO#&uQRO,5;yOOOO-E:{-E:{O#'eQRO'#ClOOQP1G.m1G.mO#'lQRO1G.lO1iQQO1G.lO2fQQO1G.lOLPQQO1G4|O1nQRO1G4|O#'zQQO1G4|O1nQRO1G1|OLXQQO1G2OOLdQQO1G2UOLoQQO1G2[O#(PQQO1G2`O,nQQO1G2bO#(XQQO1G2dO#(aQQO,59|O#(fQQO,59vO#(kQRO1G/`O#-WQRO'#DfOOQP1G/j1G/jO=mQRO1G/}O#-eQRO1G0mO#0iQQO,5<PO#0qQRO,5<PO#1SQQO1G.lO#1_QRO1G.lO#1pQQO'#FoO#2RQQO'#FrO#2dQRO1G4|O#2uQQO1G4|OLPQQO1G1|O#3cQRO'#F|O<]QQO'#FzOOQP1G2O1G2OO#3pQQO1G2OO#3uQQO1G2OO#4lQRO'#GQOOQP1G2U1G2UO#4yQQO1G2UO#5OQQO1G2UO#5lQRO'#GWOOQP1G2[1G2[O#5yQQO1G2[O<]QQO1G2`O#(SQQO1G2`OOQP1G2b1G2bO#6OQQO'#HvO#6WQQO,59zO%TQRO1G2dO<]QQO1G2dOOQP1G2f1G2fO%TQRO1G2hO2nQQO1G2hO#6]QQO1G2hO#6eQRO'#DQO#8qQRO'#GoO#8xQQO'#GoO#8}QRO'#HYO#9[QRO'#I}O#9[QRO'#I}O#9gQQO,5=YO2nQQO'#GoO#9lQRO,5=`O#9yQRO1G3yOOQO-E:r-E:rO#:TQRO,5;aO#;jQRO,5;lO#;qQRO,5?ZO#<OQQO,5?ZOOQP1G1V1G1VO#<WQRO,5;lO#<bQQO,5;nO!MoQQO,5:hO;QQQO'#EROOQP,5:j,5:jO#<gQQO,5>tO#<qQQO,5>tOOQP,5:o,5:oO#<|QQO,5:pO#=XQQO,5:rO#=^QRO,5:uOOQP1G1[1G1[O!MVQQO,5:sO#@xQRO,5:vO<]QQO,5:vO#DdQRO,5:yOOQP,5:y,5:yOOQP7+&w7+&wO%TQRO,5;tOOQP,5=h,5=hOOQP-E:z-E:zO#HOQRO,5?[OOQP1G1_1G1_O#HZQQO1G0QOOQO,5=f,5=fO#HfQQO1G4^OOQO-E:x-E:xOOOO1G.|1G.|O#HnQQO1G.|OOOO1G1e1G1eO#HsQQO1G1eOOQO'#Cn'#CnOOQO'#Cm'#CmO#HxQQO'#CmO#IQQQO'#CmO#IVQQO'#HkO#I_QQO,59WO#1SQQO7+$WO#IdQRO7+$WO#IrQRO7+$WO#JTQRO7+*hO#2uQQO7+*hOLPQQO7+*hO1nQRO7+*hOLPQQO7+'hOOQP7+'j7+'jO#3pQQO7+'jO#3uQQO7+'jOOQP7+'p7+'pO#4yQQO7+'pO#5OQQO7+'pOOQP7+'v7+'vO#5yQQO7+'vO<]QQO7+'zO#JfQQO7+'zOOQP7+'|7+'|O%TQRO7+(OO<]QQO7+(OOOQP1G/h1G/hO%TQRO1G/bO#JkQQO7+$zO#JsQQO'#DjOOQO'#Dl'#DlO#KXQQO'#DlO#KaQQO'#DmOOQO'#Hy'#HyO#KhQQO'#DgO#KsQRO'#GxO#LQQRO'#HxO#LQQRO'#HxO#L]QQO,5:QO#LbQQO'#DhO#LgQRO7+%iOOQP7+%i7+%iOOQP,5=k,5=kO#M|QQO'#FgOOQP1G1k1G1kO#0iQQO1G1kOOQP-E:}-E:}OOQP'#Fk'#FkOOQP7+$W7+$WO2fQQO7+$WO#N[QQO'#FpO#NgQQO'#IwO#NoQQO,5<ZO#NtQQO'#FsO#NyQQO'#IxO$ RQQO,5<^OOQO'#Fs'#FsO$ WQQO'#FsO$ `QQO'#FuOOQP7+*h7+*hO$ gQRO7+'hO#2uQQO7+'hO$ uQRO'#IvO$ |QQO'#F}O$!RQRO'#HUO$!`QRO'#IyO$!`QRO'#IyO$!kQQO,5<hO1VQQO'#IvO1yQQO'#IvO$!pQQO,5<fO$!{QQO'#GROOQP'#GS'#GSO$#YQRO'#GRO$#hQRO'#HWO$#uQRO'#IzO$#uQRO'#IzO$$QQQO,5<lO+fQQO'#IvOOQP'#GX'#GXO$$VQRO'#HXO$$dQRO'#I|O$$dQRO'#I|O$$oQQO,5<rO$$tQRO7+'zO$%SQQO,5>bO$%eQQO,5>bOOQO1G/f1G/fO$%mQRO7+(OO$%zQQO7+(OO$&SQRO7+(SO$&ZQQO7+(SO%TQRO7+(SO2nQQO7+(SO$&`QRO,5=ZO%TQRO,5=ZOOQP,5=t,5=tOOQP-E;W-E;WO$&pQRO,5?iOOQP1G2t1G2tO$&{QQO,5=ZP%TQRO'#GtO$'QQRO1G1WO%TQRO1G1WOOQO,5=g,5=gO$'[QRO1G4uOOQO-E:y-E:yOOQP1G1Y1G1YOOQP1G0S1G0SO$'iQQO,5:mO$'nQQO,5=eO$(PQQO1G4`OOQO-E:w-E:wOOQP1G0[1G0[O%TQRO1G0[OOQP1G0^1G0^O$(ZQQO1G0_O$(`QRO1G0bO$+zQRO1G1`P#LbQQO'#GzOOOO7+$h7+$hOOOO7+'P7+'POOQO,59X,59XO$,XQQO,59XO$,jQRO,5>VO$,qQQO,5>VOOQP1G.r1G.rOOQP<<Gr<<GrO#1SQQO<<GrO2fQQO<<GrOOQP<<NS<<NSO$,yQRO<<NSO#2uQQO<<NSOLPQQO<<NSO$-[QRO<<KSO#2uQQO<<KSOOQP<<KU<<KUO#3pQQO<<KUOOQP<<K[<<K[O#4yQQO<<K[OOQP<<Kb<<KbO$-jQRO<<KfO<]QQO<<KfO$-xQRO<<KjO$.VQQO<<KjO$._QRO7+$|OOQP<<Hf<<HfO#KaQQO'#DkOOQO,5:U,5:UOOQO,5:W,5:WO$.fQQO'#HzO$.nQQO,5:XO#,VQQO'#GwO$.sQQO,5:RO$&`QRO,5:RO%TQRO,5:ROOQP,5=d,5=dOOQP-E:v-E:vO$/OQRO,5>dOOQP1G/l1G/lOOQO,5:S,5:SO$/ZQQO'#FhO$/fQQO'#IuO$/nQQO,5<ROOQP7+'V7+'VP1iQQO'#HPO$/sQRO<<GrO<]QQO,5<[O$0RQQO,5?cO$0dQQO,5?cOOQO1G1u1G1uO<]QQO,5<_O$0lQQO,5?dO$0}QQO,5?dOOQP1G1x1G1xOOQO,5<_,5<_O$1VQQO,5<_O$1[QRO,5<aO$1pQQO,5<aOOQP<<KS<<KSO$1wQQO,5<iO<]QQO,5<iOOQP,5=p,5=pOOQP-E;S-E;SO$1|QRO,5?eOOQP1G2S1G2SO<]QQO'#GyO$2XQQO1G2QO$2aQRO,5<mO$2oQRO'#GTOOQP,5<m,5<mOOQP,5=r,5=rOOQP-E;U-E;UO$3QQRO,5?fOOQP1G2W1G2WOOQP,5=s,5=sOOQP-E;V-E;VO$3]QRO,5?hOOQP1G2^1G2^OOQO,5=a,5=aO$3hQQO1G3|OOQO-E:s-E:sO%TQRO<<KjOOQP<<Kn<<KnO%TQRO<<KnO$&SQRO<<KnO$3yQQO<<KnO$4OQRO'#H|OOQP'#H|'#H|OOQP1G2u1G2uOOQP'#Ds'#DsOOQP'#Du'#DuO$4]QRO1G2uO%TQRO1G2uO$4dQRO7+&rP$4nQRO'#G{OOQP1G0X1G0XO$4xQRO7+%vO$5PQRO7+%yOOQO1G.s1G.sO$8kQQO1G.sOOQO,5=j,5=jO$8sQRO1G3qOOQO-E:|-E:|OOQPAN=^AN=^O$8zQROAN=^OOQPANCnANCnO$9YQROANCnO#2uQQOANCnOOQPAN@nAN@nO$9kQROAN@nOOQPAN@pAN@pOOQPAN@vAN@vO$9yQROANAQO%TQROANAUO$:XQQO,5:VO$:^QQO,5>fO$:eQQO,5>fOOQO1G/s1G/sOOQO,5=c,5=cOOQO-E:u-E:uO$&`QRO1G/mO%TQRO1G/mOOQP1G/m1G/mO$:mQRO1G/mO$:tQQO,5<SO$;PQQO,5?aO$;_QQO,5?aOOQP1G1m1G1mO#1SQQOAN=^O$;gQQO1G1vOOQO,5=n,5=nO$;uQQO1G4}OOQO-E;Q-E;QO$<WQQO1G1yOOQO,5=o,5=oO$<fQQO1G5OOOQO-E;R-E;RO<]QQO1G1yO$<wQRO1G1{O<]QQO1G1{O<]QQO1G2TO$=]QRO1G2TOOQP1G2X1G2XO$=qQRO'#F}O$>PQQO'#I{O$>XQQO,5<oP2nQQO'#GuO$>^QROANAUO$&SQROANAYOOQPANAYANAYO%TQROANAYO$&`QRO7+(aO$>kQRO7+(aOOQP<<Ib<<IbO<]QQO<<IeOOQO7+$_7+$_P#'PQRO'#HOO#1SQQOG22xOOQPG29YG29YO$>rQROG29YOOQPG26YG26YO$?TQROG26pOOQO1G/q1G/qOOQO,5=b,5=bO$?bQQO1G4QOOQO-E:t-E:tOOQP7+%X7+%XO$?iQRO7+%XO$&`QRO7+%XOOQO1G1n1G1nOOQO,5=l,5=lO$?pQQO1G4{OOQO-E;O-E;OOOQPG22xG22xO<]QQO'#HRO$@OQQO7+'bP2WQQO'#HSO%TQRO7+'eP$@ZQQO'#HTO$@iQQO7+'eO$@wQRO7+'gO$A]QRO7+'oO%TQRO7+'oO$AqQRO,5?gO$BSQQO,5?gOOQP1G2Z1G2ZOOQPG26tG26tO$&SQROG26tOOQP<<K{<<K{O$&`QRO<<K{O$B[QROAN?POOQPLD(dLD(dOOQPLD.tLD.tP#,VQQO'#GvO$&`QRO<<HsOOQP<<Hs<<HsP$EvQQO'#HQO$FRQQO,5=mOOQO-E;P-E;PO$FaQRO<<KPO%TQRO<<KPO%TQRO<<KZO$FkQRO<<KZOOQO,5=q,5=qO$F{QRO1G5ROOQO-E;T-E;TOOQPLD,`LD,`OOQPANAgANAgOOQPAN>_AN>_O$G^QROAN@kO$GhQROAN@uP$=qQRO'#HV",
  stateData: "$HV~O&XOS&YOSVOSWOS~OSXOU_O[bO_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P|O!XnO!]|O!fmO!h!PO!j!QO!loO!|tO#PpO#QqO#WZO#]rO$TcO$UcO$VsO$auO$kvO$mwO$sxO$yyO$}zO%P{O%R|O%T}O%V!OO%[!RO%^!SO%a!TO&PgO&VTO&]RO&^SO&`PO&a`O&dQO'O[O'P]O'faO~O&O&ZP~P`On!UO&e!UO&f!WO~OSXOU_O_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!XnO!l!ZO#PpO#QqO#WZO#]rO&VTO&]RO&^SO&`PO&a`O&dQO'O[O'P]O'faO~O^&gP~P%TOy&gP~P%TOP!zOR!wO_!uOz!yO!q!tO!s!eO!t!eO!v!|O#W!}O#m#OO&S!aO&T!eO&U!]O&`!`O&k!]O&o!cO&q!]O&r!]O&s!]O&t!]O&u!]O&v!]O&w!]O&x!]O&y!]O&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO'Y!dO'Z!dO'[!eO']!eO'^!eO'_!fO'`!gO'a!hO~O&O%dX&P%dXi%dX~P'YO&]#PO^&zP~O!b#TO~Oh#WOk#VO&b#WO'e#YO~O$Q#[O$S#ZO'g#[O'h#YO~O&R#^O&]#^O&^#^O~O[bO!l#cO!|#bO$TcO$UcO$a#dO~O!P#kO!]#kO$V#aO$k#eO$m#fO$s#gO$y#hO$}#iO%P#jO%R#kO~P+fO!T#lO~OSXOU_O[bO_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P|O!XnO!]|O!fmO!h!PO!j!QO!loO!|tO#PpO#QqO#WZO#]rO$TcO$UcO$VsO$auO$kvO$mwO$sxO$yyO$}zO%P{O%R|O%T}O%V!OO%[!RO%^!SO%a!TO&VTO&]RO&^SO&`PO&a`O&dQO'O[O'P]O'faO~O&O%}X&P%}Xi%}X~P,sO&PgO&O&ZXi&ZX~O!P#sO~P%TO&O!eX&P!eXi!eXx!eX~P%TOSXO!|#bO~O!]#yO~P%TO$W$OO$]$PO&]#{O~O&R$QO&]$QO~O!T#lO!l#cO!|#bO~O!|$TO~OU$UO&V$UO&]$UO&^$UO~O&a`O'faO~O_$]O&V$[O&]#PO&^$[O~O_$]O!]$bO&V$[O&]#PO&^$[O~O!T$eO~On!UO&e!UO&f$hO~OP!zOR!wO_!uOz!yO!q!tO!s!eO!t!eO!v!|O#W!}O#m#OO&S!aO&T!eO&`!`O&o!cO&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO'Y!dO'Z!dO'[!eO']!eO'^!eO'_!fO'`!gO'a!hO~Ox$iO^&gXy&gX~P3oO^$kO~OSXO~Oy$lO~O!f${O!h$|O!j$}O~P%TOU%ROe%PO&R%OO&VTO&]%OO&^SO&}%QO~O!]%XO&Q%TO^'cP~P%TOQ%YOP#raR#ra_#raz#ra!q#ra!s#ra!t#ra!v#ra#W#ra#m#ra&O#ra&P#ra&S#ra&T#ra&U#ra&`#ra&k#ra&o#ra&q#ra&r#ra&s#ra&t#ra&u#ra&v#ra&w#ra&x#ra&y#ra&}#ra'P#ra'Q#ra'R#ra'S#ra'T#ra'U#ra'V#ra'W#ra'X#ra'Y#ra'Z#ra'[#ra']#ra'^#ra'_#ra'`#ra'a#ra^#rax#ray#ra!T#rac#rai#raT#ra!b#ra~OU%[O_%aOz%`O!|%eO#P%fO#Q%fO#S%gO#T%cO&V%[O&]%[O&^%[O&}%bO!s&|P~Ox%lO&P%lO&Q%jOi'dP~P%TOU%[O_%aOz%`O!|%eO#P%fO#Q%fO#S%gO#T%cO&V%[O&]%[O&^%[O&}%bO~Oc%qO^!nXx!nX~Ox%rO^&zX~O^%tO~O!T#lO~P%TOP!zOR!wO_!uOz!yO!q!tO!v!|O#W!}O~O!s#Ua!t#Ua#m#Ua&O#Ua&P#Ua&S#Ua&T#Ua&U#Ua&`#Ua&k#Ua&o#Ua&q#Ua&r#Ua&s#Ua&t#Ua&u#Ua&v#Ua&w#Ua&x#Ua&y#Ua&}#Ua'P#Ua'Q#Ua'R#Ua'S#Ua'T#Ua'U#Ua'V#Ua'W#Ua'X#Ua'Y#Ua'Z#Ua'[#Ua']#Ua'^#Ua'_#Ua'`#Ua'a#Ua^#Uax#Uay#Ua!T#Uac#Uai#UaT#Ua!b#Ua~P=tOh#WOk#VO&b#WO'e%yO~O$Q#[O$S#ZO'g#[O'h%yO~O_%|O[Za!PZa!]Za!lZa!|Za$TZa$UZa$VZa$aZa$kZa$mZa$sZa$yZa$}Za%PZa%RZa&QZaUZa&VZa&^Za~O$W&PO$]&QO&]#{O~O!|&SO~O!l&TO!|&SO~O!|&UO~Oi&ZP~P`O&PgO&O&Zai&Za~O!T&hX~P3oO&O!ea&P!eai!eax!ea~P3oO!T&`O~P3oO!b&bO~O!s#Za!t#Za#m#Za&O#Za&P#Za&S#Za&T#Za&U#Za&`#Za&k#Za&o#Za&q#Za&r#Za&s#Za&t#Za&u#Za&v#Za&w#Za&x#Za&y#Za&}#Za'P#Za'Q#Za'R#Za'S#Za'T#Za'U#Za'V#Za'W#Za'X#Za'Y#Za'Z#Za'[#Za']#Za'^#Za'_#Za'`#Za'a#Za^#Zax#Zay#Za!T#Zac#Zai#ZaT#Za!b#Za~P=tO!s#[a!t#[a#m#[a&O#[a&P#[a&S#[a&T#[a&U#[a&`#[a&k#[a&o#[a&q#[a&r#[a&s#[a&t#[a&u#[a&v#[a&w#[a&x#[a&y#[a&}#[a'P#[a'Q#[a'R#[a'S#[a'T#[a'U#[a'V#[a'W#[a'X#[a'Y#[a'Z#[a'[#[a']#[a'^#[a'_#[a'`#[a'a#[a^#[ax#[ay#[a!T#[ac#[ai#[aT#[a!b#[a~P=tO!q&dO#m$XX&O$XX&P$XXi$XX~O#m&fO&OYa&PYaiYa~O_&iO!t&hO~O!T&mO!t&hO$o&nO~O!T&rO!t&hO$o&nO~O!T&vO!t&hO~O!t&hO&k&yO~O_$]O&V$[O&]#PO&^$[O^&jP~Oc'PO&k'OO~Ox'SO%W'RO~O&O%Za&P%Zai%Za~P3oO&O%]a&P%]ai%]a~P3oOSXOU_O_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P']O!XnO!l!ZO#PpO#QqO#WZO#]rO&VTO&]'UO&^SO&`PO&a`O&dQO'O[O'P]O'faO~Ox'XO&P'XOi'qP~PN^O^&gay&ga~P%TOx'_O^&gay&ga~O&O!ci&P!cii!cix!ci~P3oO#m#OO!s#^i!t#^i&O#^i&P#^i&S#^i&T#^i&U#^i&`#^i&k#^i&o#^i&q#^i&r#^i&s#^i&t#^i&u#^i&v#^i&w#^i&x#^i&y#^i&}#^i'P#^i'Q#^i'R#^i'S#^i'T#^i'U#^i'V#^i'W#^i'X#^i'Y#^i'Z#^i'[#^i']#^i'^#^i'_#^i'`#^i'a#^i^#^ix#^iy#^i!T#^ic#^ii#^iT#^i!b#^i~P=tO#m#OO&}!_O'Q!_O'R!_O'S!_O!s#^i!t#^i&O#^i&P#^i&S#^i&T#^i&U#^i&`#^i&k#^i&o#^i&q#^i&r#^i&s#^i&t#^i&u#^i&v#^i&w#^i&x#^i&y#^i'P#^i'T#^i'U#^i'V#^i'W#^i'X#^i'Y#^i'Z#^i'[#^i']#^i'^#^i'_#^i'`#^i'a#^i^#^ix#^iy#^i!T#^ic#^ii#^iT#^i!b#^i~P=tO#m#OO&`!`O&}!_O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O!s#^i!t#^i&O#^i&P#^i&S#^i&T#^i&U#^i&k#^i&o#^i&q#^i&r#^i&s#^i&t#^i&u#^i&v#^i&w#^i&x#^i&y#^i'P#^i'W#^i'X#^i'Y#^i'Z#^i'[#^i']#^i'^#^i'_#^i'`#^i'a#^i^#^ix#^iy#^i!T#^ic#^ii#^iT#^i!b#^i~P=tO#m#OO&S!aO&`!`O&}!_O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO!s#^i!t#^i&O#^i&P#^i&T#^i&U#^i&k#^i&o#^i&q#^i&r#^i&s#^i&t#^i&u#^i&v#^i&w#^i&x#^i&y#^i'P#^i'X#^i'Y#^i'Z#^i'[#^i']#^i'^#^i'_#^i'`#^i'a#^i^#^ix#^iy#^i!T#^ic#^ii#^iT#^i!b#^i~P=tO#m#OO&S!aO&`!`O&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO!s#^i!t#^i&O#^i&P#^i&T#^i&U#^i&k#^i&o#^i&q#^i&r#^i&s#^i&t#^i&u#^i&v#^i&w#^i&x#^i&y#^i'X#^i'Y#^i'Z#^i'[#^i']#^i'^#^i'_#^i'`#^i'a#^i^#^ix#^iy#^i!T#^ic#^ii#^iT#^i!b#^i~P=tO#m#OO&S!aO&`!`O&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO!s#^i!t#^i&O#^i&P#^i&T#^i&U#^i&k#^i&o#^i&q#^i&r#^i&s#^i&t#^i&u#^i&v#^i&w#^i&x#^i&y#^i'Y#^i'Z#^i'[#^i']#^i'^#^i'_#^i'`#^i'a#^i^#^ix#^iy#^i!T#^ic#^ii#^iT#^i!b#^i~P=tO#m#OO&S!aO&`!`O&o!cO&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO!s#^i!t#^i&O#^i&P#^i&T#^i&U#^i&k#^i&q#^i&r#^i&s#^i&t#^i&u#^i&v#^i&w#^i&x#^i&y#^i'Y#^i'Z#^i'[#^i']#^i'^#^i'_#^i'`#^i'a#^i^#^ix#^iy#^i!T#^ic#^ii#^iT#^i!b#^i~P=tO#m#OO&S!aO&`!`O&o!cO&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO'Y!dO'Z!dO!s#^i!t#^i&O#^i&P#^i&T#^i&U#^i&k#^i&q#^i&r#^i&s#^i&t#^i&u#^i&v#^i&w#^i&x#^i&y#^i'[#^i']#^i'^#^i'_#^i'`#^i'a#^i^#^ix#^iy#^i!T#^ic#^ii#^iT#^i!b#^i~P=tO!s!eO!t!eO#m#OO&S!aO&T!eO&`!`O&o!cO&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO'Y!dO'Z!dO'[!eO']!eO'^!eO&O#^i&P#^i&U#^i&k#^i&q#^i&r#^i&s#^i&t#^i&u#^i&v#^i&w#^i&x#^i&y#^i'_#^i'`#^i'a#^i^#^ix#^iy#^i!T#^ic#^ii#^iT#^i!b#^i~P=tO!s!eO!t!eO#m#OO&S!aO&T!eO&`!`O&o!cO&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO'Y!dO'Z!dO'[!eO']!eO'^!eO'_!fO&O#^i&P#^i&U#^i&k#^i&q#^i&r#^i&s#^i&t#^i&u#^i&v#^i&w#^i&x#^i&y#^i'`#^i'a#^i^#^ix#^iy#^i!T#^ic#^ii#^iT#^i!b#^i~P=tO!s!eO!t!eO#m#OO&S!aO&T!eO&`!`O&o!cO&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO'Y!dO'Z!dO'[!eO']!eO'^!eO'_!fO'`!gO&O#^i&P#^i&U#^i&k#^i&q#^i&r#^i&s#^i&t#^i&u#^i&v#^i&w#^i&x#^i&y#^i'a#^i^#^ix#^iy#^i!T#^ic#^ii#^iT#^i!b#^i~P=tOP#iXR#iX!q#iX!s#iX!t#iX!v#iX#m#iX&O#iX&P#iX&S#iX&T#iX&U#iX&k#iX&o#iX&q#iX&r#iX&s#iX&t#iX&u#iX&v#iX&w#iX&x#iX&y#iX&}#iX'Q#iX'R#iX'S#iX'T#iX'U#iX'V#iX'W#iX'X#iX'Y#iX'Z#iX'[#iX']#iX'^#iX'_#iX'`#iX'a#iX^#iXx#iXy#iX!T#iXc#iXi#iXT#iX!b#iX~P%TO^#tXx#tX~P3oOc'bO~Ox'cO^'cX~O^'eO~O!t'iOx&{X!s&{X!v&{XP&{XR&{X_&{Xz&{X#W&{X#m&{X&O&{X&P&{X&S&{X&T&{X&U&{X&`&{X&k&{X&o&{X&q&{X&r&{X&s&{X&t&{X&u&{X&v&{X&w&{X&x&{X&y&{X&}&{X'P&{X'Q&{X'R&{X'S&{X'T&{X'U&{X'V&{X'W&{X'X&{X'Y&{X'Z&{X'[&{X']&{X'^&{X'_&{X'`&{X'a&{X^&{Xy&{X!y&{X!T&{Xc&{Xi&{XT&{X!b&{X~O!q'hO~P!IQOx'kO!v'mO!s&|X^&|X~O!q&{X~P!IQO^&|P~P<]O!s'qO~O_'rO~O!]'tO~P<]OU%[O&V%[O&]%[O&^%[O~Oy'wO~P3oOc'xOi#|Xx#|X&P#|X~P3oOc'xO~O&Q%jOi%pXx%pX&P%pX~P%TOx%lO&P%lOi'dX~Oi'|O~O!v'mOP#liR#li_#liz#li!q#li!s#li!t#li#W#li#m#li&O#li&P#li&S#li&T#li&U#li&`#li&k#li&o#li&q#li&r#li&s#li&t#li&u#li&v#li&w#li&x#li&y#li&}#li'P#li'Q#li'R#li'S#li'T#li'U#li'V#li'W#li'X#li'Y#li'Z#li'[#li']#li'^#li'_#li'`#li'a#li^#lix#liy#li!T#lic#lii#liT#li!b#li~O&]#PO^&za~Ox(PO^&za~O&O!ki&P!ki&U!ki&k!ki&q!ki&r!ki&s!ki&t!ki&u!ki&v!ki&w!ki&x!ki&y!ki^!kix!kiy!ki!T!kic!kii!kiT!ki!b!ki~P3oOT(SOi(RO~P3oOT(UOi(TO~P3oOe(WOf(WO&Q(VO&`PO&a`O'faO~O^&_P~P#'PO#m(]O&OYi&PYiiYi~O!|(cO~O!t&hO&k(mO~Oc(qO&k(pO~Oi(rO~O&k(sO~O!V(tOP|iR|i_|iz|i!q|i!s|i!t|i!v|i#W|i#m|i&O|i&P|i&S|i&T|i&U|i&`|i&k|i&o|i&q|i&r|i&s|i&t|i&u|i&v|i&w|i&x|i&y|i&}|i'P|i'Q|i'R|i'S|i'T|i'U|i'V|i'W|i'X|i'Y|i'Z|i'[|i']|i'^|i'_|i'`|i'a|i^|ix|iy|i!T|ic|ii|iT|i!b|i~OU(uO_(xOe(vOf(vOl(vOpkOqkOr(vO!])PO&VTO&]#PO&^SO&`PO&a`O'faO~Ox({O&P({Oi&lP~P#,VO!s#Zi!t#Zi#m#Zi&O#Zi&P#Zi&S#Zi&T#Zi&U#Zi&`#Zi&k#Zi&o#Zi&q#Zi&r#Zi&s#Zi&t#Zi&u#Zi&v#Zi&w#Zi&x#Zi&y#Zi&}#Zi'P#Zi'Q#Zi'R#Zi'S#Zi'T#Zi'U#Zi'V#Zi'W#Zi'X#Zi'Y#Zi'Z#Zi'[#Zi']#Zi'^#Zi'_#Zi'`#Zi'a#Zi^#Zix#Ziy#Zi!T#Zic#Zii#ZiT#Zi!b#Zi~P=tO!T)TO&]#{O~O!q)VO#m$Xa&O$Xa&P$Xai$Xa~O&V)XO&])XO&^)XO~O#m(]O$^)ZO&OYi&PYiiYi~OU$UO&V$UO&]$UO&^$UO!s'kP~Os)bO!])cO$h)cO&]#PO^'lP~Oc)dO!T'jii'jix'ji&P'ji~O_&iO~O[bO!l)nO!|tO$TcO$UcO$a)oO&Q%jO~Ox)jO&P)jOi'mP~P#2zO!T&mO~O!T&mO$o&nO~OU)rO[bO!l)nO!|tO$TcO$UcO$a)oO&V)rO&^)rO~Ox)tO&P)tOi'nP~P#3}O!T&rO~O!T&rO$o&nO~O[bO!l)nO!|tO$TcO$UcO$a)oO~Ox)zO&P)zOi'pP~P#5WO!T&vO~Ox*PO^&jX~O^*RO~Ox*XO%W*WO~OPtXRtX_tXztX!btX!qtX!stX!ttX!vtX#WtX#mtX&StX&TtX&`tX&k!QX&otX&}tX'PtX'QtX'RtX'StX'TtX'UtX'VtX'WtX'XtX'YtX'ZtX'[tX']tX'^tX'_tX'`tX'atX~O!b*YO~P3oO&k*ZO~Oi%|Xx%|X&P%|X~PN^Ox'XO&P'XOi'qX~Oi*_O~O^%hax%hay%ha~P3oO^&giy&gi~P%TO&O#ia&P#ia&U#ia&k#ia&q#ia&r#ia&s#ia&t#ia&u#ia&v#ia&w#ia&x#ia&y#ia^#iax#iay#ia!T#iac#iai#iaT#ia!b#ia~P3oO!]*cO~P%TO!]%XO&Q%TO^'ca~P%TOx*eO^'ca~O^#tax#ta~P3oOi*gO~O!s&|a^&|a~P<]Ox*kO!s&|a^&|a~Oy*mO!v'mO!y*nO~O^*oO~O!v'mOx!}a!s!}aP!}aR!}a_!}az!}a!q!}a!t!}a#W!}a#m!}a&O!}a&P!}a&S!}a&T!}a&U!}a&`!}a&k!}a&o!}a&q!}a&r!}a&s!}a&t!}a&u!}a&v!}a&w!}a&x!}a&y!}a&}!}a'P!}a'Q!}a'R!}a'S!}a'T!}a'U!}a'V!}a'W!}a'X!}a'Y!}a'Z!}a'[!}a']!}a'^!}a'_!}a'`!}a'a!}a^!}ay!}a!y!}a!T!}ac!}ai!}aT!}a!b!}a~O!v'mOx#Oa!s#OaP#OaR#Oa_#Oaz#Oa!q#Oa!t#Oa#W#Oa#m#Oa&O#Oa&P#Oa&S#Oa&T#Oa&U#Oa&`#Oa&k#Oa&o#Oa&q#Oa&r#Oa&s#Oa&t#Oa&u#Oa&v#Oa&w#Oa&x#Oa&y#Oa&}#Oa'P#Oa'Q#Oa'R#Oa'S#Oa'T#Oa'U#Oa'V#Oa'W#Oa'X#Oa'Y#Oa'Z#Oa'[#Oa']#Oa'^#Oa'_#Oa'`#Oa'a#Oa^#Oay#Oa!y#Oa!T#Oac#Oai#OaT#Oa!b#Oa~O!q'hOx#Ra!s#Ra!v#RaP#RaR#Ra_#Raz#Ra!t#Ra#W#Ra#m#Ra&O#Ra&P#Ra&S#Ra&T#Ra&U#Ra&`#Ra&k#Ra&o#Ra&q#Ra&r#Ra&s#Ra&t#Ra&u#Ra&v#Ra&w#Ra&x#Ra&y#Ra&}#Ra'P#Ra'Q#Ra'R#Ra'S#Ra'T#Ra'U#Ra'V#Ra'W#Ra'X#Ra'Y#Ra'Z#Ra'[#Ra']#Ra'^#Ra'_#Ra'`#Ra'a#Ra^#Ray#Ra!y#Ra!T#Rac#Rai#RaT#Ra!b#Ra~Ox%lO&P%lOi'da~O!v'mO^!nix!ni~O&]#PO^&zi~Oi*tO~Oi*uO~Oe*vOf*vO~Oc*wO~Ox*xO^&_X~O^*zO~O#m*|O&OYq&PYqiYq~O#m*|O$^*}O&OYq&PYqiYq~Oc)dO!T'jqi'jqx'jq&P'jq~O&k+[O~O}lO!T#lO~O_+aO}!^X!b!^X&o!^X^!^Xx!^X~Oe+cOf+cO~O^&nP~P#,VO}+iO!b+hO&o+fO~Oi%lXx%lX&P%lX~P#,VOx({O&P({Oi&lX~Oi+mO~O&]#PO~O&O!kq&P!kq&U!kq&k!kq&q!kq&r!kq&s!kq&t!kq&u!kq&v!kq&w!kq&x!kq&y!kq^!kqx!kqy!kq!T!kqc!kqi!kqT!kq!b!kq~P3oO&V+oO&]+oO&^+oOi'iP~Oc+uOx$dX!s$dX~Ox+vO!s'kX~O!s+xO~Oc+yO~Ox+zO^'lX~O^+|O~Os+}O&]#PO~O'P,QO~P<]Oc)dO&O$jq&P$jqi$jq~O&Q%jO~P+fOc,TO~Oi%xXx%xX&P%xX~P#2zOx)jO&P)jOi'mX~Oi,XO~Ox,YO!v'mO!T$na~OU)rO&V)rO&^)rO~P+fO_,]Oi$uXx$uX&P$uX~Oi%zXx%zX&P%zX~P#3}Ox)tO&P)tOi'nX~Oi,bO~Oi%{Xx%{X&P%{X~P#5WOx)zO&P)zOi'pX~Oi,fO~O!v'mO&O$|q&P$|qi$|q~O_$]O&V$[O&]#PO&^$[O^&ja~Ox,hO^&ja~O&O%Qq&P%Qqi%Qq~P3oO!v'mO&k,jO~O!T#lO~P3oO%W,lO~O!T#lO!fmO!h,rO!j,sO~P%TOx'XO&P'XOi'qa~O&k,uO~O^#tix#ti~P3oO!]%XO&Q%TO^'ci~P%TO!s,xO~O!v'mOx%ma!s%ma^%ma!T%ma~O!s&|i^&|i~P<]O^,zO~O!v'mOx#Oi!s#OiP#OiR#Oi_#Oiz#Oi!q#Oi!t#Oi#W#Oi#m#Oi&O#Oi&P#Oi&S#Oi&T#Oi&U#Oi&`#Oi&k#Oi&o#Oi&q#Oi&r#Oi&s#Oi&t#Oi&u#Oi&v#Oi&w#Oi&x#Oi&y#Oi&}#Oi'P#Oi'Q#Oi'R#Oi'S#Oi'T#Oi'U#Oi'V#Oi'W#Oi'X#Oi'Y#Oi'Z#Oi'[#Oi']#Oi'^#Oi'_#Oi'`#Oi'a#Oi^#Oiy#Oi!y#Oi!T#Oic#Oii#OiT#Oi!b#Oi~Oi#|ix#|i&P#|i~P3oOe,{Of,{O&`PO&a`O'faO~O^&_a~P#'POx-OO^&_a~Oc)dO!T'jyi'jyx'jy&P'jy~Oc)dO&O$jy&P$jyi$jy~O!v'mO&O$|y&P$|yi$|y~O&O%Qy&P%Qyi%Qy~P3oO!v'mO&k-[O~O!T!Oq~P3oOx-^O^&nX~O^-`O~O}-dO!b-cO&o+fO~Ox({O&P({Oi&la~O#m-gOi$[Xx$[X~Ox-hOi'iX~Oi-jO~O#m-kO&OYy&PYyiYy~OU$UO&V$UO&]$UO&^$UO!s'ka~Ox-nO!s'ka~Os)bO!])cO$h)cO&]#PO^'la~Ox-rO^'la~Oc-tO~O!v'mO!T$ia&O$ia&P$iai$iax$ia~O!]-vO~P<]Oc-wO~Ox)jO&P)jOi'ma~Ox,YO!T$ni~O_,]Oi$uax$ua&P$ua~O[bO$TcO$UcO&Q%jO^'oP~Ox)tO&P)tOi'na~Ox)zO&P)zOi'pa~O_$]O&V$[O&]#PO&^$[O^&ji~O%W.RO~Oi&pXx&pX&P&pX~P'YO!b.SO~P3oO^#tqx#tq~P3oO!]%XO&Q%TO~P%TOy.UO~P3oOc.VOx!{q!s!{q!v!{qP!{qR!{q_!{qz!{q!q!{q!t!{q#W!{q#m!{q&O!{q&P!{q&S!{q&T!{q&U!{q&`!{q&k!{q&o!{q&q!{q&r!{q&s!{q&t!{q&u!{q&v!{q&w!{q&x!{q&y!{q&}!{q'P!{q'Q!{q'R!{q'S!{q'T!{q'U!{q'V!{q'W!{q'X!{q'Y!{q'Z!{q'[!{q']!{q'^!{q'_!{q'`!{q'a!{q^!{qy!{q!y!{q!T!{qi!{qT!{q!b!{q~Oe.WOf.WO~O^&_i~P#'PO#m.YO&OY!R&PY!RiY!R~Oc)dO!T'j!Ri'j!Rx'j!R&P'j!R~Oc)dO&O$j!R&P$j!Ri$j!R~O!v'mO&O$|!R&P$|!Ri$|!R~O^._O~O^&na~P#,VOx.aO^&na~O!b.eO~P3oO&V.fO&].fO&^.fO~O&V+oO&]+oO&^+oOi'ia~Ox.hOi'ia~O!v'mO'T.kOx$di!s$di~OU$UO&V$UO&]$UO&^$UO!s'ki~O!v'mO&k.nO^$gix$gi~Os)bO!])cO$h)cO&]#PO^'li~O!v'mO!T$ii&O$ii&P$iii$iix$ii~O!v'mO&k.sOi$qix$qi&P$qi^$qi~O[bO$TcO$UcO&Q%jO~Ox.tO^'oX~O^.vO~O&O%Q!R&P%Q!Ri%Q!R~P3oO!b.zO~P3oOc)dO!T'j!Zi'j!Zx'j!Z&P'j!Z~O&O%Q!Z&P%Q!Zi%Q!Z~P3oO^&ni~P#,VO!b/PO~P3oO&V+oO&]+oO&^+oOi'ii~O'T.kOx$dq!s$dq~Os)bO!])cO$h)cO&]#PO~O!v'mO&k/VO^$gqx$gq~O!v'mO!T$iq&O$iq&P$iqi$iqx$iq~O!v'mO&k/WOi$qqx$qq&P$qq^$qq~O[bO$TcO$UcO&Q%jO^'oa~Ox/ZO^'oa~O!v'mOx!{!R!s!{!RP!{!RR!{!R_!{!Rz!{!R!q!{!R!t!{!R#W!{!R#m!{!R&O!{!R&P!{!R&S!{!R&T!{!R&U!{!R&`!{!R&k!{!R&o!{!R&q!{!R&r!{!R&s!{!R&t!{!R&u!{!R&v!{!R&w!{!R&x!{!R&y!{!R&}!{!R'P!{!R'Q!{!R'R!{!R'S!{!R'T!{!R'U!{!R'V!{!R'W!{!R'X!{!R'Y!{!R'Z!{!R'[!{!R']!{!R'^!{!R'_!{!R'`!{!R'a!{!R^!{!Ry!{!R!y!{!R!T!{!Rc!{!Ri!{!RT!{!R!b!{!R~O&V+oO&]+oO&^+oO~O!v'mOx%ua!s%ua'T%ua~O^$gyx$gy~P3oOi$qyx$qy&P$qy^$qy~P3oO[bO$TcO$UcO&Q%jO^'oi~O^$g!Rx$g!R~P3oOi$q!Rx$q!R&P$q!R^$q!R~P3oOWV'Q'Z'Y!qf'f&a&de&]~",
  goto: "!7]'rPPPPPPPPPP's'yP(`PP(c(f(nP(tPP*xPP-`PP-dP/TPPPP-d1O1O-dPPP-d2|P4pP4t5t5tP6SP-dP7U7X7_P7_7i7_7_P7l7{7lP7rP7rP-dP8P9t9|:sP;gPP<WP;g;gP;g;gP;g;gPP;gPP-d<[P<[={-d-dP-d@pAwB}DSEVFXGYHYIXJVKSKSKS-dP-dKVKVKV-dKYLfLnLt-dLw-d-dNT! a! g-d-dP! wPPPPP! {!!V!!b!!hPP!!p!#PP!#c!#u!$q!$y!%i!&VP!&_'sP'sP!&wP!']!'l'sP!'z!(Z!(a!(h'sP!(n!(x'sP'sP'sP'sP'sPP's's'sP'sP's'sP!)O!)R's!)X!)x!*O!*U!*[!*b!*h!*n!*x!+S!+Y!+`!+j!+p!+v!+|!,S!,Y!,`!,f!,p!,v!-Q!-[!-fPPPPPPPPPPP!-r!-{PP!.TPPP!.WPPP!2Z!2a!2g!3XP!3[!3_!3oP!3uPPPPPPPPP!4[!4_!6OPPPPPPPPPPPPPPPPPPP!6[!6_!6bPPPP!6e!6h!6v!6y!6|!7P!7S!7V!7YXfOg#l%YwcOdg#l%Y&m&r&v)h)j)q)t)x)z,]-z.t/Z/bR#_bR%}#_Q(Z%|V,}*x-O.XX(Y%|*x-O.X$[^OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%l&b'O'R'X'_'b'c'x(p(s*W*Y*Z*a*c*e*n+h+i,j,l,u,w-[-c-d.R.S.e.n.s.z/P/V/WW(X%|*x-O.X`(w&`(x({+a+f-^.a/OR,|*w$[_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%l&b'O'R'X'_'b'c'x(p(s*W*Y*Z*a*c*e*n+h+i,j,l,u,w-[-c-d.R.S.e.n.s.z/P/V/WQ$Z{Q&Z#jQ&g$PW(W%|*x-O.XQ(_&Q`(v&`(x({+a+f-^.a/OQ+t)ZQ,{*wR-R*}T#W`#X$]_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%l&b'O'R'X'_'b'c'x(p(s*W*Y*Z*a*c*e*n+h+i,j,l,u,w-[-c-d.R.S.e.n.s.z/P/V/W$[_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%l&b'O'R'X'_'b'c'x(p(s*W*Y*Z*a*c*e*n+h+i,j,l,u,w-[-c-d.R.S.e.n.s.z/P/V/Wa(v&`(x({+a+f-^.a/O$[_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%l&b'O'R'X'_'b'c'x(p(s*W*Y*Z*a*c*e*n+h+i,j,l,u,w-[-c-d.R.S.e.n.s.z/P/V/WQ%R!ta(u&`(x({+a+f-^.a/O$[_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%l&b'O'R'X'_'b'c'x(p(s*W*Y*Z*a*c*e*n+h+i,j,l,u,w-[-c-d.R.S.e.n.s.z/P/V/WR+`(tT#rl}W#QX%r(P*sh$^|!O#k#s$]$b'S']*P*X,h-}S'W$e'X`(y&`(x({+a+f-^.a/OW)_&i+z-r.oQ+n)PR,O)ci$^|!O#k#s$]$b'S']*P*X,h-}Q#meQ$SuQ%v#TQ&_#tQ&{$ZQ'Q$`Q(o&ZQ)R&bQ+`(tQ,k*U^,p*Y+h-c.S.e.z/PQ.Q,mQ.w.PR/].xR&a#vQ(}&`R+j({a(y&`(x({+a+f-^.a/OR+b(uWfOg#l%Y_,p*Y+h-c.S.e.z/PT!^W,o$[YOUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%l&b'O'R'X'_'b'c'x(p(s*W*Y*Z*a*c*e*n+h+i,j,l,u,w-[-c-d.R.S.e.n.s.z/P/V/WT#wo!ZQ#RXV(O%r(P*s![%]!w#O%`%a%b%f%q&n&y'P'i'k'r't(m(q)d*k+[+u+y,Q,T,Y-t-v-w.V.kQ'u%gR*h'h![%_!w#O%`%a%b%f%q&n&y'P'i'k'r't(m(q)d*k+[+u+y,Q,T,Y-t-v-w.V.kR'v%g!]%c!w#O%`%a%b%f%q&n&y'P'i'k'r't(m(q)d*k+[+u+y,Q,T,Y-t-v-w.V.kT'j%]%_$]^OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%l&b'O'R'X'_'b'c'x(p(s*W*Y*Z*a*c*e*n+h+i,j,l,u,w-[-c-d.R.S.e.n.s.z/P/V/W$[^OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%l&b'O'R'X'_'b'c'x(p(s*W*Y*Z*a*c*e*n+h+i,j,l,u,w-[-c-d.R.S.e.n.s.z/P/V/W#T!lW!X#q#u#v$c$d$m$r$s$t$u$v$w$y%S%h%i%u%w%z'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/a#Z!iW!X#q#u#v$c$d$m$o$p$q$r$s$t$u$v$w$y%S%h%i%u%w%z'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/a#X!jW!X#q#u#v$c$d$m$p$q$r$s$t$u$v$w$y%S%h%i%u%w%z'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/a#V!kW!X#q#u#v$c$d$m$q$r$s$t$u$v$w$y%S%h%i%u%w%z'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/a#R!mW!X#q#u#v$c$d$m$s$t$u$v$w$y%S%h%i%u%w%z'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/a#P!nW!X#q#u#v$c$d$m$t$u$v$w$y%S%h%i%u%w%z'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/a!}!oW!X#q#u#v$c$d$m$u$v$w$y%S%h%i%u%w%z'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/a!{!pW!X#q#u#v$c$d$m$v$w$y%S%h%i%u%w%z'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/a!y!qW!X#q#u#v$c$d$m$w$y%S%h%i%u%w%z'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/a!w!rW!X#q#u#v$c$d$m$y%S%h%i%u%w%z'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/a!u!sW!X#q#u#v$c$d$m%S%h%i%u%w%z'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/aR$x!sR%R!t#e!vW!X#U#q#u#v#x#z$c$d$m$n$o$p$q$r$s$t$u$v$w$y%S%h%i%u%w%z&c'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/aQ%V!uV*d'c*e,wX%U!u'c*e,wR%Z!v#e!xW!X#U#q#u#v#x#z$c$d$m$n$o$p$q$r$s$t$u$v$w$y%S%h%i%u%w%z&c'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/a#e!{W!X#U#q#u#v#x#z$c$d$m$n$o$p$q$r$s$t$u$v$w$y%S%h%i%u%w%z&c'V'^'a'f)Q*S*U*b*r+]+_,m,o,t,v,y-f.O.P.T.^.d.x/U/X/`/aQ%n!zR'y%lS%k!z%l[)i&m)j,].t/Z/bT,S)h-zT#[a#]Q#}sS&O#a$OR(^&PW#|s#a$O&PV)S&d)V+sQ)U&dR+r)VQ+p)TV.g-h.h/RQ)Y&fQ*{(]Q-Q*|Q.j-kR.|.YWfOg#l%YQ)l&mQ)v&rQ,U)jR,_)tQ$RtQ&R#bQ&l$TQ(b&SQ(d&UR+R(cQ&k$RQ&q$VQ&u$WQ&x$XQ&z$YQ(a&RQ(g&VQ(j&WQ(l&XQ(n&YQ)g&lQ+Q(bQ+T(dR-U+RQ)]&hV-m+v-n.mQ$VwQ$WxQ$XyQ$YzQ&V#fQ&W#gQ&X#hQ&Y#iX)[&h+v-n.mQ&j$RS(`&R&kQ)f&lS+P(a(bS+S(d)gS-T+Q+RQ-W+TR.[-UQ)`&iV-q+z-r.oQ)e&jQ+O(`Q,R)fQ-S+PQ-V+SQ.Z-TQ.]-WR.}.[Q&p$VQ&t$WS(f&V&qS(i&W&uQ+V(gR+X(jQ&o$VU(e&V&p&qS+U(f(gR-X+VQ)l&mQ,U)jQ-{,]V/Y.t/Z/bQ&s$WU(h&W&t&uS+W(i(jR-Y+XQ)v&rR,_)tS)s&r)tR,[)qQ,^)sR-y,[Q&w$XS(k&X&xR+Y(lQ)|&vR,c)zR$f!TQ'Z$eR*['XWdOg#l%YY#`d)h)q)x-zS)h&m)jS)q&r)tS)x&v)zX-z,].t/Z/bQ#X`R%x#XQ!VQR$g!VQ$j!XR'`$jQ*Q&|R,i*QQ-_+dR.b-_Q+g(zR-b+gQ(|&`S+k(|+lR+l(}Q'l%^S*l'l,ZR,Z)pQ%s#RR(Q%sQ'd%VR*f'dQ%m!zS'z%m'{R'{%nQ#]aR%{#]Q*y(ZR-P*yQ&e#|R)W&eQ-i+pR.i-iQ.l-lR/T.lQ+w)]R-o+wQ+{)`R-s+{Q)k&mS,V)k,WR,W)lQ.u-{R/[.uQ)u&rS,`)u,aR,a)vQ){&vS,d){,eR,e)|Q'Y$eS*]'Y*^R*^'ZUhO#l%YS#oh#pR#piQjOQ&]#lR'g%YUiO#l%YR#ngR([%|WWOg#l%YS!XUVQ#U^S#ql}Q#umQ#vnS#xpqQ#zrQ$c!RQ$d!SQ$m!^Q$n!iQ$o!jQ$p!kQ$q!lQ$r!mQ$s!nQ$t!oQ$u!pQ$v!qQ$w!rQ$y!sW%S!u'c*e,wQ%h!yS%i!z%lQ%u#TQ%w#VQ%z#ZQ&c#yS'V$e'XU'^$i'_*aQ'a${Q'f%XQ)Q&bQ*S'OQ*U'RQ*b'bQ*r'xQ+](pQ+_(sQ,m*W^,o*Y+h-c.S.e.z/PQ,t*ZQ,v*cQ,y*nQ-f+iQ.O,jQ.P,lQ.T,uQ.^-[Q.d-dQ.x.RQ/U.nQ/X.sQ/`/VR/a/WQ!YUR![VQ#tlR$`}Q$_|Q$a!OQ&[#kQ&^#sQ&|$]Q'T$bQ*V'SQ*`']U,g*P,h-}R,n*XR&}$]R)O&`S(z&`({S+d(x+aQ-a+fV.`-^.a/OQ+e(xR-]+aQ,q*YQ-e+hQ.c-cQ.y.SQ/Q.eQ/^.zR/_/PR#SXW%^!w%a'i'rQ%p#OQ'n%`Q'p%bQ's%fQ'}%qQ)p&nQ*O&yQ*T'PU*j'k*k,YQ*q'tQ+Z(mQ+^(qQ,P)dQ-Z+[Q-l+uQ-p+yQ-u,QQ-x,TQ.p-tQ.q-vQ.r-wQ.{.VR/S.kQ%d!wQ'o%aQ*i'iR*p'rR$z!sR%W!uR%o!zR+q)T`eOg#l%Y&m&r)j)tT)y&v)zR)^&hR)a&iR)m&mR)w&rR-|,]R)}&vR'[$e",
  nodeNames: "\u26A0 { { < ( FormatSpec None LineComment DocComment Program ImportDeclaration Attribute @ AttributeName ) ( AttributeArgs AttributeArg ArgumentName : ArithOp Integer Float String Escape } Interpolation { Char CString Escape Boolean true false null self VariableName TypeName ConstName ParenthesizedExpression , ] [ ListExpression IfExpression if LetCondition const VariableDefinition ConstDefinition TupleBinding { Block else MatchExpression match MatchBody MatchArm BindingPattern mut VariantPattern PatternArgs LiteralPattern TuplePattern => AssignStatement AssignOp ReturnStatement return BreakStatement break ContinueStatement continue ClosureExpression async ClosureParams ClosureParam TypeName QualifiedType . GenericType > < TypeArgs ? OptionalType ArrayType ; TupleType FunctionType fn PointerType HandleType shared weak AnyType any void UnaryExpression LogicOp ! BitOp BitOp HandleExpression AwaitExpression await BinaryExpression ArithOp ArithOp BitOp BitOp BitOp RangeOp CompareOp LogicOp LogicOp LogicOp ReturnStatement BreakStatement ContinueStatement CastExpression as MemberExpression PropertyName TupleIndex DerefOp CallExpression ArgList Argument ArgumentName Block GenericExpression TypeArgs IndexExpression StructLiteral StructLiteralBody Entry FieldName TryExpression UnwrapExpression Escape Interpolation { pub export import pkg ImportPath Namespace ImportList ImportName c link ImportAlias FunctionDeclaration unsafe FunctionName TypeParams TypeParam TypeDefinition ParamList Param own ReturnType ExternDeclaration extern StructDeclaration struct Implements implements StructBody FieldDeclaration EnumDeclaration enum EnumBody Variant VariantName VariantFields InterfaceDeclaration interface InterfaceBody FunctionSignature TypeAlias type TestDeclaration test VariableDeclaration var WhileStatement while ForStatement for in BreakStatement ContinueStatement AssertStatement assert DeferStatement defer UnsafeBlock SelectStatement select SelectBody SelectArm ExpressionStatement",
  maxTerm: 309,
  context: trackContext,
  nodeProps: [
    ["openedBy", 14, "(", 25, "{", 41, "[", 81, "<"],
    ["closedBy", 15, ")", 42, "]", 51, "}", 82, ">"]
  ],
  skippedNodes: [0, 7, 8],
  repeatNodeCount: 25,
  tokenData: "3a~RvXY#iYZ#w]^#ipq#iqr#|rs$Zuv$nvw${wx%bxy'kyz'pz{'u{|([|}(q}!O(v!O!P)]!P!Q)r!Q!R+s!R![-n![!]/O!]!^/T!^!_/Y!_!`/w!`!a0^!a!b0c!b!c0p!c!}0u!}#O1W#P#Q1]#Q#R1b#R#S1o#T#V1o#V#W2Q#W#o1o#o#p2k#p#q2p#q#r3V#r#s3[~#nR&X~XY#i]^#ipq#i~#|O&Y~~$RP#W~!_!`$U~$ZO']~~$`P&a~rs$c~$fPrs$i~$nO'f~~$sP'R~!_!`$v~${O&u~~%QQ'P~vw%W!_!`%]~%]O'_~~%bO&v~~%eVOY%zZw%zx#O%z#O#P&V#P;'S%z;'S;=`'e<%lO%z~%}Pwx&Q~&VOl~~&YUOY%zZ#i%z#i#j&l#j;'S%z;'S;=`'e<%lO%z~&oQwx&Q#o#p&u~&xVOY&uZw&ux#q&u#q#r%z#r;'S&u;'S;=`'_<%lO&u~'bP;=`<%l&u~'hP;=`<%l%z~'pO_~~'uO^~~'zQ&}~uv(Q!_!`(V~(VO'S~~([O&s~~(aQ'T~uv(g!_!`(l~(lO'U~~(qO&q~~(vOx~~({Q&`~uv)R!_!`)W~)WO'V~~)]O&r~~)bP!q~!O!P)e~)jP'Y~!_!`)m~)rO'Z~~)wQ'Q~!P!Q)}!_!`+n~*SWV~OY*lZq*lqr+Tr!P*l!P!Q+T!Q;'S*l;'S;=`*}<%lO*l~*qSV~OY*lZ;'S*l;'S;=`*}<%lO*l~+QP;=`<%l*l~+[SW~V~OY+TZ;'S+T;'S;=`+h<%lO+T~+kP;=`<%l+T~+sO&t~~+xZe~!O!P,k!Q![-n!d!e.S!g!h-S!q!r.b!z!{.m#R#S-n#U#V.S#X#Y-S#c#d.b#l#m.m~,nP!Q![,q~,vSf~!Q![,q!g!h-S#R#S,q#X#Y-S~-VR{|-`}!O-`!Q![-f~-cP!Q![-f~-kPf~!Q![-f~-sTe~!O!P,k!Q![-n!g!h-S#R#S-n#X#Y-S~.XRe~!Q!R.S!R!S.S#R#S.S~.gQe~!Q!Y.b#R#S.b~.rSe~!Q![.m!c!i.m#R#S.m#T#Z.m~/TOc~~/YO!y~~/_Q!t~!^!_/e!_!`/r~/jP'W~!_!`/m~/rO&y~~/wO'^~~/|Q&k~!_!`0S!`!a0X~0XO'[~~0^O!b~~0cO!s~~0hP!v~!a!b0k~0pO'a~~0uO[~~0zS&^~!Q![0u!c!}0u#R#S0u#T#o0u~1]Oz~~1bOy~~1gP'X~!_!`1j~1oO&x~~1tS&]~!Q![1o!c!}1o#R#S1o#T#o1o~2VT&]~rs2f!Q![1o!c!}1o#R#S1o#T#o1o~2kO&d~~2pO!T~~2uQ&o~!_!`2{#p#q3Q~3QO&w~~3VO'`~~3[Oi~~3aO'O~",
  tokenizers: [uniTokens, 3, new import_lr2.LocalTokenGroup("#P~RRrs[#O#Pa#o#p!y~aO'e~~dUOYvZ#iv#i#j{#j;'Sv;'S;=`!s<%lOv~{Oh~~!QPh~#o#p!T~!WVOY!TZr!Ts#q!T#q#rv#r;'S!T;'S;=`!m<%lO!T~!pP;=`<%l!T~!vP;=`<%lv~#OOk~~", 92, 248), new import_lr2.LocalTokenGroup("#]~RRrs[#O#Pm#o#p#V~_Prsb~ePrsh~mO'h~~pUOY!SZ#i!S#i#j!X#j;'S!S;'S;=`#P<%lO!S~!XO$Q~~!^P$Q~#o#p!a~!dVOY!aZr!as#q!a#q#r!S#r;'S!a;'S;=`!y<%lO!a~!|P;=`<%l!a~#SP;=`<%l!S~#[O$S~~", 104, 299), new import_lr2.LocalTokenGroup("y~RQrsX#O#P^~^O&f~~aSOYmZ;'Sm;'S;=`r<%lOm~rOn~~uP;=`<%lm~", 40, 251)],
  topRules: { "Program": [0, 9] },
  specialized: [{ term: 244, get: (value, stack) => specializeCap(value, stack) << 1, external: specializeCap }, { term: 243, get: (value) => spec_identifier[value] || -1 }],
  tokenPrec: 8136
});

// src/highlight.js
var import_highlight = require("@lezer/highlight");
var uniHighlighting = (0, import_highlight.styleTags)({
  "if else match select while for in break continue return await defer": import_highlight.tags.controlKeyword,
  "fn struct enum interface type const var test extern": import_highlight.tags.definitionKeyword,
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
        "Block StructBody EnumBody InterfaceBody MatchBody StructLiteralBody ImportList": braces,
        "ArgList ParamList ClosureParams ParenthesizedExpression VariantFields PatternArgs TupleType TuplePattern TupleBinding": parens,
        "ListExpression ArrayType": brackets,
        "VariableDeclaration AssignStatement ExpressionStatement ReturnStatement AssertStatement DeferStatement": continued
      }),
      import_language2.foldNodeProp.add({
        "Block StructBody EnumBody InterfaceBody MatchBody StructLiteralBody ImportList ListExpression ArgList": import_language2.foldInside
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
