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
var spec_identifier = { __proto__: null, true: 64, false: 66, null: 68, self: 70, if: 90, const: 94, else: 106, match: 110, mut: 118, return: 136, break: 140, continue: 144, async: 148, extern: 180, fn: 182, shared: 188, weak: 190, any: 194, void: 196, await: 212, as: 244, pub: 288, export: 290, import: 292, pkg: 295, c: 305, link: 307, unsafe: 312, own: 326, struct: 334, implements: 338, enum: 346, interface: 358, type: 366, test: 370, var: 374, while: 378, for: 382, in: 384, assert: 392, defer: 396, select: 403 };
var parser = import_lr2.LRParser.deserialize({
  version: 14,
  states: "!KQO$qQROOOOQP'#Cp'#CpO$xO`O'#CyOOQP'#DQ'#DQOOQP'#DR'#DROOQP'#DS'#DSO&zQRO'#DTO'RQRO'#DXO*RQRO'#GpO*`QQO'#DyO*hQQO'#DwOOQP'#Ed'#EdOOQP'#Ef'#EfOOQP'#Eg'#EgO%TQRO'#EcOOQP'#Ho'#HoO*mOSO'#CsO*{OWO'#CsO+ZQRO'#CgOOQP'#Gq'#GqO+zQQO'#CfO,nQQO'#FmOOQP'#Hh'#HhO0RQRO'#HZO0`QRO'#HgO0`QRO'#HgQOQQOOOOQP'#C{'#C{O0kQRO'#DYO0rQRO'#DqO%TQRO'#DdO1SQRO'#DwO1[QRO'#EhO%TQRO'#EhO%TQRO'#EiO1cQQO'#CfO1nQRO'#IvO1vQQO'#GkO2RQQO'#FwO2ZQQO'#FxO2ZQQO'#GOO2ZQQO'#GUO2ZQQO'#GYO2iQQO'#G[O2qQQO'#G^O0kQRO'#G`O3PQQO'#GbOOQP'#Ge'#GeOOQP'#Gf'#GfO%TQRO'#GgO%TQRO'#GiO3bQQO'#GlOOOO'#Gs'#GsO3gO`O,59eOOQP,59e,59eO5xQRO'#HsO6VQQO,59oO6[QRO'#DwO6aQQO,59sOOQP'#Dp'#DpO%TQRO,5:ZOOQP'#El'#ElOOQP'#Em'#EmOOQP'#En'#EnOOQP'#Eo'#EoOOQP'#Ep'#EpOOQP'#Eq'#EqOOQP'#Er'#ErOOQP'#Es'#EsOOQP'#Et'#EtOOQP'#Eu'#EuO%TQRO,5;VO%TQRO,5;VO%TQRO,5;VO%TQRO,5;VO%TQRO,5;VO%TQRO,5;VO%TQRO,5;VO%TQRO,5;VO%TQRO,5;VO%TQRO,5;VO6fQRO,5;VO6sQRO,5;gO7[QRO'#FQO7iQRO,5;kO;TQQO'#FVOOQP,5;p,5;pO%TQRO,5;rO<RQRO'#FYOOQP,5;s,5;sOOQP,5;w,5;wOOQP,5;x,5;xO<cQQO,5;eOOQO'#D^'#D^O=^QQO'#DzO=iQQO'#IWO=qQQO,5:eO=vQRO,5:cO>fQRO,5:}O%TQRO'#CvOOOO'#Gr'#GrOAjOSO,59_OOQP,59_,59_O%TQRO'#F`OOOO'#G}'#G}OAxOWO,59_OOQP'#Ci'#CiOBWQRO,59ROOQP-E:o-E:oOCkQQO,59QO1nQRO,5?bOCvQQO,5?bOC{QQO,5?bODTQQO,5<cO2ZQQO,5<dO2ZQQO,5<jO2ZQQO,5<pO2ZQQO,5<tO2iQQO,5<vO2qQQO,5<xOD]QRO'#DbOOQP,5<X,5<XOOQP,5=u,5=uOOQP-E;X-E;XODdQRO,5>RODoQRO'#HtOOQO'#Ht'#HtO2qQQO'#D[O,nQQO,59tODvQRO,5:]OEWQRO,5:OOE_QQO,5:cOEdQRO,5;SO%TQRO,5;SOHhQRO,5;TOOQP'#Fg'#FgOKlQRO'#FfOK}QRO,59QO1iQQO,59QO2iQQO,59QOOQO'#Fo'#FoOL]QQO,5?bOOQP,5=V,5=VO1nQRO,5<cOOQO'#Fr'#FrOLeQQO,5<dOLpQQO,5<jOL{QQO,5<pOMTQQO,5<tO,nQQO,5<vOOQO'#D_'#D_OM]QQO'#D`OOQO'#Hu'#HuOMnQQO,5<xO,nQQO,5<zOMvQQO,5<|O2qQQO,5<|ONOQRO,5=RON]QRO,5=TO!!dQRO'#GnOOQP,5=W,5=WOOOO-E:q-E:qOOQP1G/P1G/PO!!qQRO,5>_O!!{QQO,5>_OOQP1G/Z1G/ZOOQP1G/_1G/_O!#WQRO1G/uO!#hQRO1G0qO!&lQRO1G0qO!)pQRO1G0qO!,tQRO1G0qO!/xQRO1G0qO!2|QRO1G0qO!6QQRO1G0qO!9UQRO1G0qO!<YQRO1G0qO!?^QRO1G0qOOQP'#In'#InO!BbQRO1G0qOOQP1G0q1G0qO!EfQRO'#EvOOQP'#Ew'#EwOOQP'#Ex'#ExOOQP'#E|'#E|OOQP'#E}'#E}OOQP'#FO'#FOOOQP1G1R1G1RO!HpQRO'#FROOQO'#FS'#FSO!HzQQO'#FRO!IPQQO'#IoO!IXQQO,5;lO%TQRO'#FROD]QRO'#FTOOQP1G1V1G1VOOQP'#D{'#D{O!LuQRO'#IXO!L|QQO'#IYO!M[QRO'#IXO<cQQO'#EUO!McQQO'#EWO<cQQO'#E[OOQP'#IX'#IXO!MjQQO,5;qO!MoQQO'#EXO!MtQQO'#EXO!MyQQO'#E]O!NQQQO'#E`O!N`QRO1G1^O!NgQRO'#FZOOQO'#F['#F[O!NwQQO'#FZO!N|QRO'#G|O# ^QRO'#IpO# ^QRO'#IpO# iQQO,5;tO# nQRO1G1PO<cQQO,5:fO#%VQQO,5>rO#%_QQO,5>rOOQO1G0P1G0PO#%gQRO1G/}OOQP1G/}1G/}O#&|QRO,59bOOOO-E:p-E:pOOQP1G.y1G.yO#'WQRO,5;zOOOO-E:{-E:{O#'vQRO'#ClOOQP1G.m1G.mO#'}QRO1G.lO1iQQO1G.lO2iQQO1G.lOL]QQO1G4|O1nQRO1G4|O#(]QQO1G4|O1nQRO1G1}O2ZQQO1G2OOLeQQO1G2OOLpQQO1G2UOL{QQO1G2[O#(bQQO1G2`O,nQQO1G2bO#(jQQO1G2dO#(rQQO,59|O#(wQQO,59vO#(|QRO1G/`O#-iQRO'#DfOOQP1G/j1G/jO=vQRO1G/}O#-vQRO1G0nO#0zQQO,5<QO#1SQRO,5<QO#1eQQO1G.lO#1pQRO1G.lO#2RQQO'#FpO#2dQQO'#FsO#2uQRO1G4|O#3WQQO1G4|OL]QQO1G1}O#3tQRO'#F|O<cQQO'#FzOOQP1G2O1G2OO#4RQQO1G2OO#4WQQO1G2OO#4}QRO'#GQOOQP1G2U1G2UO#5[QQO1G2UO#5aQQO1G2UO#5}QRO'#GWOOQP1G2[1G2[O#6[QQO1G2[O<cQQO1G2`O#(eQQO1G2`OOQP1G2b1G2bO#6aQQO'#HvO#6iQQO,59zO%TQRO1G2dO<cQQO1G2dOOQP1G2f1G2fO%TQRO1G2hO2qQQO1G2hO#6nQQO1G2hO#6vQRO'#DQO#9SQRO'#GoO#9ZQQO'#GoO#9`QRO'#HYO#9mQRO'#I}O#9mQRO'#I}O#9xQQO,5=YO2qQQO'#GoO#9}QRO,5=`O#:[QRO1G3yOOQO-E:r-E:rO#:fQRO,5;bO#;{QRO,5;mO#<SQRO,5?ZO#<aQQO,5?ZOOQP1G1W1G1WO#<iQRO,5;mO#<sQQO,5;oO!NQQQO,5:hO;TQQO'#EROOQP,5:j,5:jO#<xQQO,5>tO#=SQQO,5>tOOQP,5:o,5:oO#=_QQO,5:pO#=jQQO,5:rO#=oQRO,5:vOOQP1G1]1G1]O!McQQO,5:sO#AZQQO,5:sO#A`QRO,5:wO<cQQO,5:wO#DzQRO,5:zOOQP,5:z,5:zOOQP7+&x7+&xO%TQRO,5;uOOQP,5=h,5=hOOQP-E:z-E:zO#HfQRO,5?[OOQP1G1`1G1`O#HqQQO1G0QOOQO,5=f,5=fO#H|QQO1G4^OOQO-E:x-E:xOOOO1G.|1G.|O#IUQQO1G.|OOOO1G1f1G1fO#IZQQO1G1fOOQO'#Cn'#CnOOQO'#Cm'#CmO#I`QQO'#CmO#IhQQO'#CmO#ImQQO'#HkO#IuQQO,59WO#1eQQO7+$WO#IzQRO7+$WO#JYQRO7+$WO#JkQRO7+*hO#3WQQO7+*hOL]QQO7+*hO1nQRO7+*hOL]QQO7+'iOLeQQO7+'jOOQP7+'j7+'jO#4RQQO7+'jO#4WQQO7+'jOOQP7+'p7+'pO#5[QQO7+'pO#5aQQO7+'pOOQP7+'v7+'vO#6[QQO7+'vO<cQQO7+'zO#J|QQO7+'zOOQP7+'|7+'|O%TQRO7+(OO<cQQO7+(OOOQP1G/h1G/hO%TQRO1G/bO#KRQQO7+$zO#KZQQO'#DjOOQO'#Dl'#DlO#KoQQO'#DlO#KwQQO'#DmOOQO'#Hy'#HyO#LOQQO'#DgO#LZQRO'#GxO#LhQRO'#HxO#LhQRO'#HxO#LsQQO,5:QO#LxQQO'#DhO#L}QRO7+%iOOQP7+%i7+%iOOQP,5=k,5=kO#NdQQO'#FhOOQP1G1l1G1lO#0zQQO1G1lOOQP-E:}-E:}OOQP'#Fl'#FlOOQP7+$W7+$WO2iQQO7+$WO#NrQQO'#FqO#N}QQO'#IwO$ VQQO,5<[O$ [QQO'#FtO$ aQQO'#IxO$ iQQO,5<_OOQO'#Ft'#FtO$ nQQO'#FtO$ vQQO'#FvOOQP7+*h7+*hO$ }QRO7+'iO#3WQQO7+'iO$!]QRO'#IvO$!dQQO'#F}O$!iQRO'#HUO$!vQRO'#IyO$!vQRO'#IyO$#RQQO,5<hO1VQQO'#IvO1yQQO'#IvO$#WQQO,5<fO$#cQQO'#GROOQP'#GS'#GSO$#pQRO'#GRO$$OQRO'#HWO$$]QRO'#IzO$$]QRO'#IzO$$hQQO,5<lO+fQQO'#IvOOQP'#GX'#GXO$$mQRO'#HXO$$zQRO'#I|O$$zQRO'#I|O$%VQQO,5<rO$%[QRO7+'zO$%jQQO,5>bO$%{QQO,5>bOOQO1G/f1G/fO$&TQRO7+(OO$&bQQO7+(OO$&jQRO7+(SO$&qQQO7+(SO%TQRO7+(SO2qQQO7+(SO$&vQRO,5=ZO%TQRO,5=ZOOQP,5=t,5=tOOQP-E;W-E;WO$'WQRO,5?iOOQP1G2t1G2tO$'cQQO,5=ZP%TQRO'#GtO$'hQRO1G1XO%TQRO1G1XOOQO,5=g,5=gO$'rQRO1G4uOOQO-E:y-E:yOOQP1G1Z1G1ZOOQP1G0S1G0SO$(PQQO,5:mO$(UQQO,5=eO$(gQQO1G4`OOQO-E:w-E:wOOQP1G0[1G0[O%TQRO1G0[OOQP1G0^1G0^O$(qQQO1G0_O!McQQO1G0_O$(vQRO1G0cO$,bQRO1G1aP#LxQQO'#GzOOOO7+$h7+$hOOOO7+'Q7+'QOOQO,59X,59XO$,oQQO,59XO$-QQRO,5>VO$-XQQO,5>VOOQP1G.r1G.rOOQP<<Gr<<GrO#1eQQO<<GrO2iQQO<<GrOOQP<<NS<<NSO$-aQRO<<NSO#3WQQO<<NSOL]QQO<<NSO$-rQRO<<KTO#3WQQO<<KTOOQP<<KU<<KUO#4RQQO<<KUO#4WQQO<<KUOOQP<<K[<<K[O#5[QQO<<K[OOQP<<Kb<<KbO$.QQRO<<KfO<cQQO<<KfO$.`QRO<<KjO$.mQQO<<KjO$.uQRO7+$|OOQP<<Hf<<HfO#KwQQO'#DkOOQO,5:U,5:UOOQO,5:W,5:WO$.|QQO'#HzO$/UQQO,5:XO#,hQQO'#GwO$/ZQQO,5:RO$&vQRO,5:RO%TQRO,5:ROOQP,5=d,5=dOOQP-E:v-E:vO$/fQRO,5>dOOQP1G/l1G/lOOQO,5:S,5:SO$/qQQO'#FiO$/|QQO'#IuO$0UQQO,5<SOOQP7+'W7+'WP1iQQO'#HPO$0ZQRO<<GrO<cQQO,5<]O$0iQQO,5?cO$0zQQO,5?cOOQO1G1v1G1vO<cQQO,5<`O$1SQQO,5?dO$1eQQO,5?dOOQP1G1y1G1yOOQO,5<`,5<`O$1mQQO,5<`O$1rQRO,5<bO$2WQQO,5<bOOQP<<KT<<KTO$2_QQO,5<iO<cQQO,5<iOOQP,5=p,5=pOOQP-E;S-E;SO$2dQRO,5?eOOQP1G2S1G2SO<cQQO'#GyO$2oQQO1G2QO$2wQRO,5<mO$3VQRO'#GTOOQP,5<m,5<mOOQP,5=r,5=rOOQP-E;U-E;UO$3hQRO,5?fOOQP1G2W1G2WOOQP,5=s,5=sOOQP-E;V-E;VO$3sQRO,5?hOOQP1G2^1G2^OOQO,5=a,5=aO$4OQQO1G3|OOQO-E:s-E:sO%TQRO<<KjOOQP<<Kn<<KnO%TQRO<<KnO$&jQRO<<KnO$4aQQO<<KnO$4fQRO'#H|OOQP'#H|'#H|OOQP1G2u1G2uOOQP'#Ds'#DsOOQP'#Du'#DuO$4sQRO1G2uO%TQRO1G2uO$4zQRO7+&sP$5UQRO'#G{OOQP1G0X1G0XO$5`QRO7+%vO$5gQRO7+%yO$9RQQO7+%yOOQO1G.s1G.sO$9WQQO1G.sOOQO,5=j,5=jO$9`QRO1G3qOOQO-E:|-E:|OOQPAN=^AN=^O$9gQROAN=^OOQPANCnANCnO$9uQROANCnO#3WQQOANCnOOQPAN@oAN@oO$:WQROAN@oOOQPAN@pAN@pO#4RQQOAN@pOOQPAN@vAN@vO$:fQROANAQO%TQROANAUO$:tQQO,5:VO$:yQQO,5>fO$;QQQO,5>fOOQO1G/s1G/sOOQO,5=c,5=cOOQO-E:u-E:uO$&vQRO1G/mO%TQRO1G/mOOQP1G/m1G/mO$;YQRO1G/mO$;aQQO,5<TO$;lQQO,5?aO$;zQQO,5?aOOQP1G1n1G1nO#1eQQOAN=^O$<SQQO1G1wOOQO,5=n,5=nO$<bQQO1G4}OOQO-E;Q-E;QO$<sQQO1G1zOOQO,5=o,5=oO$=RQQO1G5OOOQO-E;R-E;RO<cQQO1G1zO$=dQRO1G1|O<cQQO1G1|O<cQQO1G2TO$=xQRO1G2TOOQP1G2X1G2XO$>^QRO'#F}O$>lQQO'#I{O$>tQQO,5<oP2qQQO'#GuO$>yQROANAUO$&jQROANAYOOQPANAYANAYO%TQROANAYO$&vQRO7+(aO$?WQRO7+(aOOQP<<Ib<<IbO<cQQO<<IeO$?_QRO<<IeOOQO7+$_7+$_P#'bQRO'#HOO#1eQQOG22xOOQPG29YG29YO$ByQROG29YOOQPG26ZG26ZOOQPG26[G26[O$C[QROG26pOOQO1G/q1G/qOOQO,5=b,5=bO$CiQQO1G4QOOQO-E:t-E:tOOQP7+%X7+%XO$CpQRO7+%XO$&vQRO7+%XOOQO1G1o1G1oOOQO,5=l,5=lO$CwQQO1G4{OOQO-E;O-E;OOOQPG22xG22xO<cQQO'#HRO$DVQQO7+'cP2ZQQO'#HSO%TQRO7+'fP$DbQQO'#HTO$DpQQO7+'fO$EOQRO7+'hO$EdQRO7+'oO%TQRO7+'oO$ExQRO,5?gO$FZQQO,5?gOOQP1G2Z1G2ZOOQPG26tG26tO$&jQROG26tOOQP<<K{<<K{O$&vQRO<<K{O$FcQROAN?PO<cQQOAN?POOQPLD(dLD(dOOQPLD.tLD.tP#,hQQO'#GvO$&vQRO<<HsOOQP<<Hs<<HsP$I}QQO'#HQO$JYQQO,5=mOOQO-E;P-E;PO$JhQRO<<KQO%TQRO<<KQO%TQRO<<KZO$JrQRO<<KZOOQO,5=q,5=qO$KSQRO1G5ROOQO-E;T-E;TOOQPLD,`LD,`OOQPANAgANAgO$KeQROG24kOOQPAN>_AN>_O% PQROAN@lO% ZQROAN@uP$>^QRO'#HV",
  stateData: "% x~O&XOS&YOSVOSWOS~OSXOU_O[bO_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P|O!XnO!]|O!fmO!h!PO!j!QO!loO!|vO!}tO#QpO#RqO#XZO#^rO$UcO$VcO$WsO$buO$mwO$sxO$yyO$}zO%P{O%R|O%T}O%V!OO%[!RO%^!SO%a!TO&PgO&VTO&]RO&^SO&`PO&a`O&dQO'O[O'P]O'faO~O&O&ZP~P`On!UO&e!UO&f!WO~OSXOU_O_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!XnO!l!ZO#QpO#RqO#XZO#^rO&VTO&]RO&^SO&`PO&a`O&dQO'O[O'P]O'faO~O^&gP~P%TOy&gP~P%TOP!zOR!wO_!uOz!yO!q!tO!s!eO!t!eO!v!|O#X!}O#n#OO&S!aO&T!eO&U!]O&`!`O&k!]O&o!cO&q!]O&r!]O&s!]O&t!]O&u!]O&v!]O&w!]O&x!]O&y!]O&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO'Y!dO'Z!dO'[!eO']!eO'^!eO'_!fO'`!gO'a!hO~O&O%dX&P%dXi%dX~P'YO&]#PO^&zP~O!b#TO~Oh#WOk#VO&b#WO'e#YO~O$R#[O$T#ZO'g#[O'h#YO~O&R#^O&]#^O&^#^O~O[bO!l#cO!}#bO$UcO$VcO$b#dO~O!P#kO!]#kO!|#eO$W#aO$m#fO$s#gO$y#hO$}#iO%P#jO%R#kO~P+fO!T#lO~OSXOU_O[bO_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P|O!XnO!]|O!fmO!h!PO!j!QO!loO!|vO!}tO#QpO#RqO#XZO#^rO$UcO$VcO$WsO$buO$mwO$sxO$yyO$}zO%P{O%R|O%T}O%V!OO%[!RO%^!SO%a!TO&VTO&]RO&^SO&`PO&a`O&dQO'O[O'P]O'faO~O&O%}X&P%}Xi%}X~P,sO&PgO&O&ZXi&ZX~O!P#sO~P%TO&O!eX&P!eXi!eXx!eX~P%TOSXO!}#bO~O!]#yO~P%TO$X$OO$^$PO&]#{O~O&R$QO&]$QO~O!T#lO!l#cO!}#bO~O!}$TO$m#fO~OU$UO&V$UO&]$UO&^$UO~O&a`O'faO~O_$]O&V$[O&]#PO&^$[O~O_$]O!]$bO&V$[O&]#PO&^$[O~O!T$eO~On!UO&e!UO&f$hO~OP!zOR!wO_!uOz!yO!q!tO!s!eO!t!eO!v!|O#X!}O#n#OO&S!aO&T!eO&`!`O&o!cO&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO'Y!dO'Z!dO'[!eO']!eO'^!eO'_!fO'`!gO'a!hO~Ox$iO^&gXy&gX~P3rO^$kO~OSXO~Oy$lO~O!f${O!h$|O!j$}O~P%TOU%ROe%PO&R%OO&VTO&]%OO&^SO&}%QO~O!]%XO&Q%TO^'cP~P%TOQ%YOP#saR#sa_#saz#sa!q#sa!s#sa!t#sa!v#sa#X#sa#n#sa&O#sa&P#sa&S#sa&T#sa&U#sa&`#sa&k#sa&o#sa&q#sa&r#sa&s#sa&t#sa&u#sa&v#sa&w#sa&x#sa&y#sa&}#sa'P#sa'Q#sa'R#sa'S#sa'T#sa'U#sa'V#sa'W#sa'X#sa'Y#sa'Z#sa'[#sa']#sa'^#sa'_#sa'`#sa'a#sa^#sax#say#sa!T#sac#sai#saT#sa!b#sa~OU%[O_%aOz%`O!|%fO!}%eO#Q%gO#R%gO#T%hO#U%cO&V%[O&]%[O&^%[O&}%bO!s&|P~Ox%mO&P%mO&Q%kOi'dP~P%TOU%[O_%aOz%`O!|%fO!}%eO#Q%gO#R%gO#T%hO#U%cO&V%[O&]%[O&^%[O&}%bO~Oc%rO^!nXx!nX~Ox%sO^&zX~O^%uO~O!T#lO~P%TOP!zOR!wO_!uOz!yO!q!tO!v!|O#X!}O~O!s#Va!t#Va#n#Va&O#Va&P#Va&S#Va&T#Va&U#Va&`#Va&k#Va&o#Va&q#Va&r#Va&s#Va&t#Va&u#Va&v#Va&w#Va&x#Va&y#Va&}#Va'P#Va'Q#Va'R#Va'S#Va'T#Va'U#Va'V#Va'W#Va'X#Va'Y#Va'Z#Va'[#Va']#Va'^#Va'_#Va'`#Va'a#Va^#Vax#Vay#Va!T#Vac#Vai#VaT#Va!b#Va~P=}Oh#WOk#VO&b#WO'e%zO~O$R#[O$T#ZO'g#[O'h%zO~O_%}O[Za!PZa!]Za!lZa!|Za!}Za$UZa$VZa$WZa$bZa$mZa$sZa$yZa$}Za%PZa%RZa&QZaUZa&VZa&^Za~O$X&QO$^&RO&]#{O~O!}&TO~O!l&UO!}&TO~O!}&VO$m&WO~Oi&ZP~P`O&PgO&O&Zai&Za~O!T&hX~P3rO&O!ea&P!eai!eax!ea~P3rO!T&bO~P3rO!b&dO~O!s#[a!t#[a#n#[a&O#[a&P#[a&S#[a&T#[a&U#[a&`#[a&k#[a&o#[a&q#[a&r#[a&s#[a&t#[a&u#[a&v#[a&w#[a&x#[a&y#[a&}#[a'P#[a'Q#[a'R#[a'S#[a'T#[a'U#[a'V#[a'W#[a'X#[a'Y#[a'Z#[a'[#[a']#[a'^#[a'_#[a'`#[a'a#[a^#[ax#[ay#[a!T#[ac#[ai#[aT#[a!b#[a~P=}O!s#]a!t#]a#n#]a&O#]a&P#]a&S#]a&T#]a&U#]a&`#]a&k#]a&o#]a&q#]a&r#]a&s#]a&t#]a&u#]a&v#]a&w#]a&x#]a&y#]a&}#]a'P#]a'Q#]a'R#]a'S#]a'T#]a'U#]a'V#]a'W#]a'X#]a'Y#]a'Z#]a'[#]a']#]a'^#]a'_#]a'`#]a'a#]a^#]ax#]ay#]a!T#]ac#]ai#]aT#]a!b#]a~P=}O!q&fO#n$YX&O$YX&P$YXi$YX~O#n&hO&OYa&PYaiYa~O_&kO!t&jO~O!T&oO!t&jO$o&pO~O!T&tO!t&jO$o&pO~O!T&xO!t&jO~O!t&jO&k&{O~O_$]O&V$[O&]#PO&^$[O^&jP~Oc'RO&k'QO~Ox'UO%W'TO~O&O%Za&P%Zai%Za~P3rO&O%]a&P%]ai%]a~P3rOSXOU_O_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P'_O!XnO!l!ZO#QpO#RqO#XZO#^rO&VTO&]'WO&^SO&`PO&a`O&dQO'O[O'P]O'faO~Ox'ZO&P'ZOi'qP~PNjO^&gay&ga~P%TOx'aO^&gay&ga~O&O!ci&P!cii!cix!ci~P3rO#n#OO!s#_i!t#_i&O#_i&P#_i&S#_i&T#_i&U#_i&`#_i&k#_i&o#_i&q#_i&r#_i&s#_i&t#_i&u#_i&v#_i&w#_i&x#_i&y#_i&}#_i'P#_i'Q#_i'R#_i'S#_i'T#_i'U#_i'V#_i'W#_i'X#_i'Y#_i'Z#_i'[#_i']#_i'^#_i'_#_i'`#_i'a#_i^#_ix#_iy#_i!T#_ic#_ii#_iT#_i!b#_i~P=}O#n#OO&}!_O'Q!_O'R!_O'S!_O!s#_i!t#_i&O#_i&P#_i&S#_i&T#_i&U#_i&`#_i&k#_i&o#_i&q#_i&r#_i&s#_i&t#_i&u#_i&v#_i&w#_i&x#_i&y#_i'P#_i'T#_i'U#_i'V#_i'W#_i'X#_i'Y#_i'Z#_i'[#_i']#_i'^#_i'_#_i'`#_i'a#_i^#_ix#_iy#_i!T#_ic#_ii#_iT#_i!b#_i~P=}O#n#OO&`!`O&}!_O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O!s#_i!t#_i&O#_i&P#_i&S#_i&T#_i&U#_i&k#_i&o#_i&q#_i&r#_i&s#_i&t#_i&u#_i&v#_i&w#_i&x#_i&y#_i'P#_i'W#_i'X#_i'Y#_i'Z#_i'[#_i']#_i'^#_i'_#_i'`#_i'a#_i^#_ix#_iy#_i!T#_ic#_ii#_iT#_i!b#_i~P=}O#n#OO&S!aO&`!`O&}!_O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO!s#_i!t#_i&O#_i&P#_i&T#_i&U#_i&k#_i&o#_i&q#_i&r#_i&s#_i&t#_i&u#_i&v#_i&w#_i&x#_i&y#_i'P#_i'X#_i'Y#_i'Z#_i'[#_i']#_i'^#_i'_#_i'`#_i'a#_i^#_ix#_iy#_i!T#_ic#_ii#_iT#_i!b#_i~P=}O#n#OO&S!aO&`!`O&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO!s#_i!t#_i&O#_i&P#_i&T#_i&U#_i&k#_i&o#_i&q#_i&r#_i&s#_i&t#_i&u#_i&v#_i&w#_i&x#_i&y#_i'X#_i'Y#_i'Z#_i'[#_i']#_i'^#_i'_#_i'`#_i'a#_i^#_ix#_iy#_i!T#_ic#_ii#_iT#_i!b#_i~P=}O#n#OO&S!aO&`!`O&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO!s#_i!t#_i&O#_i&P#_i&T#_i&U#_i&k#_i&o#_i&q#_i&r#_i&s#_i&t#_i&u#_i&v#_i&w#_i&x#_i&y#_i'Y#_i'Z#_i'[#_i']#_i'^#_i'_#_i'`#_i'a#_i^#_ix#_iy#_i!T#_ic#_ii#_iT#_i!b#_i~P=}O#n#OO&S!aO&`!`O&o!cO&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO!s#_i!t#_i&O#_i&P#_i&T#_i&U#_i&k#_i&q#_i&r#_i&s#_i&t#_i&u#_i&v#_i&w#_i&x#_i&y#_i'Y#_i'Z#_i'[#_i']#_i'^#_i'_#_i'`#_i'a#_i^#_ix#_iy#_i!T#_ic#_ii#_iT#_i!b#_i~P=}O#n#OO&S!aO&`!`O&o!cO&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO'Y!dO'Z!dO!s#_i!t#_i&O#_i&P#_i&T#_i&U#_i&k#_i&q#_i&r#_i&s#_i&t#_i&u#_i&v#_i&w#_i&x#_i&y#_i'[#_i']#_i'^#_i'_#_i'`#_i'a#_i^#_ix#_iy#_i!T#_ic#_ii#_iT#_i!b#_i~P=}O!s!eO!t!eO#n#OO&S!aO&T!eO&`!`O&o!cO&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO'Y!dO'Z!dO'[!eO']!eO'^!eO&O#_i&P#_i&U#_i&k#_i&q#_i&r#_i&s#_i&t#_i&u#_i&v#_i&w#_i&x#_i&y#_i'_#_i'`#_i'a#_i^#_ix#_iy#_i!T#_ic#_ii#_iT#_i!b#_i~P=}O!s!eO!t!eO#n#OO&S!aO&T!eO&`!`O&o!cO&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO'Y!dO'Z!dO'[!eO']!eO'^!eO'_!fO&O#_i&P#_i&U#_i&k#_i&q#_i&r#_i&s#_i&t#_i&u#_i&v#_i&w#_i&x#_i&y#_i'`#_i'a#_i^#_ix#_iy#_i!T#_ic#_ii#_iT#_i!b#_i~P=}O!s!eO!t!eO#n#OO&S!aO&T!eO&`!`O&o!cO&}!_O'P]O'Q!_O'R!_O'S!_O'T!`O'U!`O'V!`O'W!aO'X!bO'Y!dO'Z!dO'[!eO']!eO'^!eO'_!fO'`!gO&O#_i&P#_i&U#_i&k#_i&q#_i&r#_i&s#_i&t#_i&u#_i&v#_i&w#_i&x#_i&y#_i'a#_i^#_ix#_iy#_i!T#_ic#_ii#_iT#_i!b#_i~P=}OP#jXR#jX!q#jX!s#jX!t#jX!v#jX#n#jX&O#jX&P#jX&S#jX&T#jX&U#jX&k#jX&o#jX&q#jX&r#jX&s#jX&t#jX&u#jX&v#jX&w#jX&x#jX&y#jX&}#jX'Q#jX'R#jX'S#jX'T#jX'U#jX'V#jX'W#jX'X#jX'Y#jX'Z#jX'[#jX']#jX'^#jX'_#jX'`#jX'a#jX^#jXx#jXy#jX!T#jXc#jXi#jXT#jX!b#jX~P%TO^#uXx#uX~P3rOc'dO~Ox'eO^'cX~O^'gO~O!t'kOx&{X!s&{X!v&{XP&{XR&{X_&{Xz&{X#X&{X#n&{X&O&{X&P&{X&S&{X&T&{X&U&{X&`&{X&k&{X&o&{X&q&{X&r&{X&s&{X&t&{X&u&{X&v&{X&w&{X&x&{X&y&{X&}&{X'P&{X'Q&{X'R&{X'S&{X'T&{X'U&{X'V&{X'W&{X'X&{X'Y&{X'Z&{X'[&{X']&{X'^&{X'_&{X'`&{X'a&{X^&{Xy&{X!y&{X!T&{Xc&{Xi&{XT&{X!b&{X~O!q'jO~P!I^Ox'mO!v'oO!s&|X^&|X~O!q&{X~P!I^O^&|P~P<cO!s'sO~O_'tO~O!}'uO~O!]'wO~P<cOU%[O&V%[O&]%[O&^%[O~Oy'zO~P3rOc'{Oi#}Xx#}X&P#}X~P3rOc'{O~O&Q%kOi%pXx%pX&P%pX~P%TOx%mO&P%mOi'dX~Oi(PO~O!v'oOP#miR#mi_#miz#mi!q#mi!s#mi!t#mi#X#mi#n#mi&O#mi&P#mi&S#mi&T#mi&U#mi&`#mi&k#mi&o#mi&q#mi&r#mi&s#mi&t#mi&u#mi&v#mi&w#mi&x#mi&y#mi&}#mi'P#mi'Q#mi'R#mi'S#mi'T#mi'U#mi'V#mi'W#mi'X#mi'Y#mi'Z#mi'[#mi']#mi'^#mi'_#mi'`#mi'a#mi^#mix#miy#mi!T#mic#mii#miT#mi!b#mi~O&]#PO^&za~Ox(SO^&za~O&O!ki&P!ki&U!ki&k!ki&q!ki&r!ki&s!ki&t!ki&u!ki&v!ki&w!ki&x!ki&y!ki^!kix!kiy!ki!T!kic!kii!kiT!ki!b!ki~P3rOT(VOi(UO~P3rOT(XOi(WO~P3rOe(ZOf(ZO&Q(YO&`PO&a`O'faO~O^&_P~P#'bO#n(`O&OYi&PYiiYi~O!}(fO~O!t&jO&k(qO~Oc(uO&k(tO~Oi(vO~O&k(wO~O!V(xOP|iR|i_|iz|i!q|i!s|i!t|i!v|i#X|i#n|i&O|i&P|i&S|i&T|i&U|i&`|i&k|i&o|i&q|i&r|i&s|i&t|i&u|i&v|i&w|i&x|i&y|i&}|i'P|i'Q|i'R|i'S|i'T|i'U|i'V|i'W|i'X|i'Y|i'Z|i'[|i']|i'^|i'_|i'`|i'a|i^|ix|iy|i!T|ic|ii|iT|i!b|i~OU(yO_(|Oe(zOf(zOl(zOpkOqkOr(zO!])TO&VTO&]#PO&^SO&`PO&a`O'faO~Ox)PO&P)POi&lP~P#,hO!s#[i!t#[i#n#[i&O#[i&P#[i&S#[i&T#[i&U#[i&`#[i&k#[i&o#[i&q#[i&r#[i&s#[i&t#[i&u#[i&v#[i&w#[i&x#[i&y#[i&}#[i'P#[i'Q#[i'R#[i'S#[i'T#[i'U#[i'V#[i'W#[i'X#[i'Y#[i'Z#[i'[#[i']#[i'^#[i'_#[i'`#[i'a#[i^#[ix#[iy#[i!T#[ic#[ii#[iT#[i!b#[i~P=}O!T)XO&]#{O~O!q)ZO#n$Ya&O$Ya&P$Yai$Ya~O&V)]O&])]O&^)]O~O#n(`O$_)_O&OYi&PYiiYi~OU$UO&V$UO&]$UO&^$UO!s'kP~Os)fO!])gO$i)gO&]#PO^'lP~Oc)hO!T'jii'jix'ji&P'ji~O_&kO~O[bO!l)rO!}tO$UcO$VcO$b)sO&Q%kO~Ox)nO&P)nOi'mP~P#3]O!T&oO~O!T&oO$o&pO~OU)vO[bO!l)rO!}tO$UcO$VcO$b)sO&V)vO&^)vO~Ox)xO&P)xOi'nP~P#4`O!T&tO~O!T&tO$o&pO~O[bO!l)rO!}tO$UcO$VcO$b)sO~Ox*OO&P*OOi'pP~P#5iO!T&xO~Ox*TO^&jX~O^*VO~Ox*]O%W*[O~OPtXRtX_tXztX!btX!qtX!stX!ttX!vtX#XtX#ntX&StX&TtX&`tX&k!QX&otX&}tX'PtX'QtX'RtX'StX'TtX'UtX'VtX'WtX'XtX'YtX'ZtX'[tX']tX'^tX'_tX'`tX'atX~O!b*^O~P3rO&k*_O~Oi%|Xx%|X&P%|X~PNjOx'ZO&P'ZOi'qX~Oi*cO~O^%hax%hay%ha~P3rO^&giy&gi~P%TO&O#ja&P#ja&U#ja&k#ja&q#ja&r#ja&s#ja&t#ja&u#ja&v#ja&w#ja&x#ja&y#ja^#jax#jay#ja!T#jac#jai#jaT#ja!b#ja~P3rO!]*gO~P%TO!]%XO&Q%TO^'ca~P%TOx*iO^'ca~O^#uax#ua~P3rOi*kO~O!s&|a^&|a~P<cOx*oO!s&|a^&|a~Oy*qO!v'oO!y*rO~O^*sO~O!v'oOx#Oa!s#OaP#OaR#Oa_#Oaz#Oa!q#Oa!t#Oa#X#Oa#n#Oa&O#Oa&P#Oa&S#Oa&T#Oa&U#Oa&`#Oa&k#Oa&o#Oa&q#Oa&r#Oa&s#Oa&t#Oa&u#Oa&v#Oa&w#Oa&x#Oa&y#Oa&}#Oa'P#Oa'Q#Oa'R#Oa'S#Oa'T#Oa'U#Oa'V#Oa'W#Oa'X#Oa'Y#Oa'Z#Oa'[#Oa']#Oa'^#Oa'_#Oa'`#Oa'a#Oa^#Oay#Oa!y#Oa!T#Oac#Oai#OaT#Oa!b#Oa~O_*uO~O!v'oOx#Pa!s#PaP#PaR#Pa_#Paz#Pa!q#Pa!t#Pa#X#Pa#n#Pa&O#Pa&P#Pa&S#Pa&T#Pa&U#Pa&`#Pa&k#Pa&o#Pa&q#Pa&r#Pa&s#Pa&t#Pa&u#Pa&v#Pa&w#Pa&x#Pa&y#Pa&}#Pa'P#Pa'Q#Pa'R#Pa'S#Pa'T#Pa'U#Pa'V#Pa'W#Pa'X#Pa'Y#Pa'Z#Pa'[#Pa']#Pa'^#Pa'_#Pa'`#Pa'a#Pa^#Pay#Pa!y#Pa!T#Pac#Pai#PaT#Pa!b#Pa~O!q'jOx#Sa!s#Sa!v#SaP#SaR#Sa_#Saz#Sa!t#Sa#X#Sa#n#Sa&O#Sa&P#Sa&S#Sa&T#Sa&U#Sa&`#Sa&k#Sa&o#Sa&q#Sa&r#Sa&s#Sa&t#Sa&u#Sa&v#Sa&w#Sa&x#Sa&y#Sa&}#Sa'P#Sa'Q#Sa'R#Sa'S#Sa'T#Sa'U#Sa'V#Sa'W#Sa'X#Sa'Y#Sa'Z#Sa'[#Sa']#Sa'^#Sa'_#Sa'`#Sa'a#Sa^#Say#Sa!y#Sa!T#Sac#Sai#SaT#Sa!b#Sa~Ox%mO&P%mOi'da~O!v'oO^!nix!ni~O&]#PO^&zi~Oi*yO~Oi*zO~Oe*{Of*{O~Oc*|O~Ox*}O^&_X~O^+PO~O#n+RO&OYq&PYqiYq~O#n+RO$_+SO&OYq&PYqiYq~Oc)hO!T'jqi'jqx'jq&P'jq~O&k+bO~O}lO!T#lO~O_+gO}!^X!b!^X&o!^X^!^Xx!^X~Oe+iOf+iO~O^&nP~P#,hO}+oO!b+nO&o+lO~Oi%lXx%lX&P%lX~P#,hOx)PO&P)POi&lX~Oi+sO~O&]#PO~O&O!kq&P!kq&U!kq&k!kq&q!kq&r!kq&s!kq&t!kq&u!kq&v!kq&w!kq&x!kq&y!kq^!kqx!kqy!kq!T!kqc!kqi!kqT!kq!b!kq~P3rO&V+uO&]+uO&^+uOi'iP~Oc+{Ox$eX!s$eX~Ox+|O!s'kX~O!s,OO~Oc,PO~Ox,QO^'lX~O^,SO~Os,TO&]#PO~O'P,WO~P<cOc)hO&O$kq&P$kqi$kq~O&Q%kO~P+fOc,ZO~Oi%xXx%xX&P%xX~P#3]Ox)nO&P)nOi'mX~Oi,_O~Ox,`O!v'oO!T$na~OU)vO&V)vO&^)vO~P+fO_,cOi$uXx$uX&P$uX~Oi%zXx%zX&P%zX~P#4`Ox)xO&P)xOi'nX~Oi,hO~Oi%{Xx%{X&P%{X~P#5iOx*OO&P*OOi'pX~Oi,lO~O!v'oO&O$|q&P$|qi$|q~O_$]O&V$[O&]#PO&^$[O^&ja~Ox,nO^&ja~O&O%Qq&P%Qqi%Qq~P3rO!v'oO&k,pO~O!T#lO~P3rO%W,rO~O!T#lO!fmO!h,xO!j,yO~P%TOx'ZO&P'ZOi'qa~O&k,{O~O^#uix#ui~P3rO!]%XO&Q%TO^'ci~P%TO!s-OO~O!v'oOx%ma!s%ma^%ma!T%ma~O!s&|i^&|i~P<cO^-QO~O!v'oOx#Pi!s#PiP#PiR#Pi_#Piz#Pi!q#Pi!t#Pi#X#Pi#n#Pi&O#Pi&P#Pi&S#Pi&T#Pi&U#Pi&`#Pi&k#Pi&o#Pi&q#Pi&r#Pi&s#Pi&t#Pi&u#Pi&v#Pi&w#Pi&x#Pi&y#Pi&}#Pi'P#Pi'Q#Pi'R#Pi'S#Pi'T#Pi'U#Pi'V#Pi'W#Pi'X#Pi'Y#Pi'Z#Pi'[#Pi']#Pi'^#Pi'_#Pi'`#Pi'a#Pi^#Piy#Pi!y#Pi!T#Pic#Pii#PiT#Pi!b#Pi~Oi#}ix#}i&P#}i~P3rOe-SOf-SO&`PO&a`O'faO~O^&_a~P#'bOx-VO^&_a~Oc)hO!T'jyi'jyx'jy&P'jy~Oc)hO&O$ky&P$kyi$ky~O!v'oO&O$|y&P$|yi$|y~O&O%Qy&P%Qyi%Qy~P3rO!v'oO&k-dO~O!T!Oq~P3rOx-fO^&nX~O^-hO~O}-lO!b-kO&o+lO~Ox)PO&P)POi&la~O#n-oOi$]Xx$]X~Ox-pOi'iX~Oi-rO~O#n-sO&OYy&PYyiYy~OU$UO&V$UO&]$UO&^$UO!s'ka~Ox-vO!s'ka~Os)fO!])gO$i)gO&]#PO^'la~Ox-zO^'la~Oc-|O~O!v'oO!T$ja&O$ja&P$jai$jax$ja~O!].OO~P<cOc.PO~Ox)nO&P)nOi'ma~Ox,`O!T$ni~O_,cOi$uax$ua&P$ua~O[bO$UcO$VcO&Q%kO^'oP~Ox)xO&P)xOi'na~Ox*OO&P*OOi'pa~O_$]O&V$[O&]#PO&^$[O^&ji~O%W.ZO~Oi&pXx&pX&P&pX~P'YO!b.[O~P3rO^#uqx#uq~P3rO!]%XO&Q%TO~P%TOy.^O~P3rOc._Ox!{q!s!{q!v!{qP!{qR!{q_!{qz!{q!q!{q!t!{q#X!{q#n!{q&O!{q&P!{q&S!{q&T!{q&U!{q&`!{q&k!{q&o!{q&q!{q&r!{q&s!{q&t!{q&u!{q&v!{q&w!{q&x!{q&y!{q&}!{q'P!{q'Q!{q'R!{q'S!{q'T!{q'U!{q'V!{q'W!{q'X!{q'Y!{q'Z!{q'[!{q']!{q'^!{q'_!{q'`!{q'a!{q^!{qy!{q!y!{q!T!{qi!{qT!{q!b!{q~O^.`O~Oe.aOf.aO~O^&_i~P#'bO#n.cO&OY!R&PY!RiY!R~Oc)hO!T'j!Ri'j!Rx'j!R&P'j!R~Oc)hO&O$k!R&P$k!Ri$k!R~O!v'oO&O$|!R&P$|!Ri$|!R~O^.iO~O^&na~P#,hOx.kO^&na~O!b.oO~P3rO&V.pO&].pO&^.pO~O&V+uO&]+uO&^+uOi'ia~Ox.rOi'ia~O!v'oO'T.uOx$ei!s$ei~OU$UO&V$UO&]$UO&^$UO!s'ki~O!v'oO&k.xO^$hix$hi~Os)fO!])gO$i)gO&]#PO^'li~O!v'oO!T$ji&O$ji&P$jii$jix$ji~O!v'oO&k.}Oi$qix$qi&P$qi^$qi~O[bO$UcO$VcO&Q%kO~Ox/OO^'oX~O^/QO~O&O%Q!R&P%Q!Ri%Q!R~P3rO!b/UO~P3rOc/WOx!{y!s!{y!v!{yP!{yR!{y_!{yz!{y!q!{y!t!{y#X!{y#n!{y&O!{y&P!{y&S!{y&T!{y&U!{y&`!{y&k!{y&o!{y&q!{y&r!{y&s!{y&t!{y&u!{y&v!{y&w!{y&x!{y&y!{y&}!{y'P!{y'Q!{y'R!{y'S!{y'T!{y'U!{y'V!{y'W!{y'X!{y'Y!{y'Z!{y'[!{y']!{y'^!{y'_!{y'`!{y'a!{y^!{yy!{y!y!{y!T!{yi!{yT!{y!b!{y~Oc)hO!T'j!Zi'j!Zx'j!Z&P'j!Z~O&O%Q!Z&P%Q!Zi%Q!Z~P3rO^&ni~P#,hO!b/[O~P3rO&V+uO&]+uO&^+uOi'ii~O'T.uOx$eq!s$eq~Os)fO!])gO$i)gO&]#PO~O!v'oO&k/bO^$hqx$hq~O!v'oO!T$jq&O$jq&P$jqi$jqx$jq~O!v'oO&k/cOi$qqx$qq&P$qq^$qq~O[bO$UcO$VcO&Q%kO^'oa~Ox/fO^'oa~O!v'oOx!{!R!s!{!RP!{!RR!{!R_!{!Rz!{!R!q!{!R!t!{!R#X!{!R#n!{!R&O!{!R&P!{!R&S!{!R&T!{!R&U!{!R&`!{!R&k!{!R&o!{!R&q!{!R&r!{!R&s!{!R&t!{!R&u!{!R&v!{!R&w!{!R&x!{!R&y!{!R&}!{!R'P!{!R'Q!{!R'R!{!R'S!{!R'T!{!R'U!{!R'V!{!R'W!{!R'X!{!R'Y!{!R'Z!{!R'[!{!R']!{!R'^!{!R'_!{!R'`!{!R'a!{!R^!{!Ry!{!R!y!{!R!T!{!Rc!{!Ri!{!RT!{!R!b!{!R~O&V+uO&]+uO&^+uO~O!v'oOx%ua!s%ua'T%ua~O^$hyx$hy~P3rOi$qyx$qy&P$qy^$qy~P3rO[bO$UcO$VcO&Q%kO^'oi~O!v'oOx!{!Z!s!{!ZP!{!ZR!{!Z_!{!Zz!{!Z!q!{!Z!t!{!Z#X!{!Z#n!{!Z&O!{!Z&P!{!Z&S!{!Z&T!{!Z&U!{!Z&`!{!Z&k!{!Z&o!{!Z&q!{!Z&r!{!Z&s!{!Z&t!{!Z&u!{!Z&v!{!Z&w!{!Z&x!{!Z&y!{!Z&}!{!Z'P!{!Z'Q!{!Z'R!{!Z'S!{!Z'T!{!Z'U!{!Z'V!{!Z'W!{!Z'X!{!Z'Y!{!Z'Z!{!Z'[!{!Z']!{!Z'^!{!Z'_!{!Z'`!{!Z'a!{!Z^!{!Zy!{!Z!y!{!Z!T!{!Zc!{!Zi!{!ZT!{!Z!b!{!Z~O^$h!Rx$h!R~P3rOi$q!Rx$q!R&P$q!R^$q!R~P3rOWV'Q'Z'Y!qf'f&a&de&]~",
  goto: "!7y'rPPPPPPPPPP's'yP(`PP(c(f(nP(tPP*xPP-`PP-dP/TPPPP-d1O1O-dPPP-d2|P4pP4t5t5tP6SP-dP7U7X7_P7_7i7_7_P7l7{7lP7rP7rP-dP8P9t9|:uP;kPP<^P;k;kP;k;kPP;k;kPP;kPP-d<bP<b>R-d-dP-d@vA}CTDYE]F_G`H`I_J]KYKYKY-dP-dK]K]K]-dK`LlLtLz-dL}-d-dNZ! g! m-d-dP! }PPPPP!!R!!]!!h!!nPP!!v!#VP!#i!#{!$z!%S!%u!&cP!&k's'sP!'TP!'m!(R'sP!(a!(p!(v!(}'sP!)T!)_'sP'sP'sP'sP'sPP's's'sP'sP's'sP!)e!)h's!)n!*_!*e!*k!*q!*w!*}!+T!+_!+i!+o!+u!,P!,V!,]!,c!,i!,o!,u!,{!-V!-]!-g!-q!-{PPPPPPPPPPP!.X!.bPP!.jPPP!.mPPP!2p!2v!2|!3nP!3q!3t!4UP!4[PPPPPPPPP!4q!4t!6iPPPPPPPPPPPPPPPPPPP!6x!6{!7OPPPP!7R!7U!7d!7g!7j!7m!7p!7s!7vXfOg#l%YwcOdg#l%Y&o&t&x)l)n)u)x)|*O,c.S/O/f/nR#_bR&O#_Q(^%}V-U*}-V.bX(]%}*}-V.b$[^OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%m&d'Q'T'Z'a'd'e'{(t(w*[*^*_*e*g*i*r+n+o,p,r,{,}-d-k-l.Z.[.o.x.}/U/[/b/cW([%}*}-V.b`({&b(|)P+g+l-f.k/ZR-T*|$[_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%m&d'Q'T'Z'a'd'e'{(t(w*[*^*_*e*g*i*r+n+o,p,r,{,}-d-k-l.Z.[.o.x.}/U/[/b/cQ$Z{Q&]#jQ&i$PW(Z%}*}-V.bQ(b&R`(z&b(|)P+g+l-f.k/ZQ+z)_Q-S*|R-Y+ST#W`#X$]_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%m&d'Q'T'Z'a'd'e'{(t(w*[*^*_*e*g*i*r+n+o,p,r,{,}-d-k-l.Z.[.o.x.}/U/[/b/c$[_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%m&d'Q'T'Z'a'd'e'{(t(w*[*^*_*e*g*i*r+n+o,p,r,{,}-d-k-l.Z.[.o.x.}/U/[/b/ca(z&b(|)P+g+l-f.k/Z$[_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%m&d'Q'T'Z'a'd'e'{(t(w*[*^*_*e*g*i*r+n+o,p,r,{,}-d-k-l.Z.[.o.x.}/U/[/b/cQ%R!ta(y&b(|)P+g+l-f.k/Z$[_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%m&d'Q'T'Z'a'd'e'{(t(w*[*^*_*e*g*i*r+n+o,p,r,{,}-d-k-l.Z.[.o.x.}/U/[/b/cR+f(xT#rl}W#QX%s(S*xh$^|!O#k#s$]$b'U'_*T*],n.VS'Y$e'Z`(}&b(|)P+g+l-f.k/ZW)c&k,Q-z.yQ+t)TR,U)gi$^|!O#k#s$]$b'U'_*T*],n.VQ#meQ$SuQ%w#TQ&a#tQ&}$ZQ'S$`Q(s&]Q)V&dQ+f(xQ,q*Y^,v*^+n-k.[.o/U/[Q.Y,sQ/R.XR/h/SR&c#vQ)R&bR+p)Pa(}&b(|)P+g+l-f.k/ZR+h(yWfOg#l%Y_,v*^+n-k.[.o/U/[T!^W,u$[YOUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%m&d'Q'T'Z'a'd'e'{(t(w*[*^*_*e*g*i*r+n+o,p,r,{,}-d-k-l.Z.[.o.x.}/U/[/b/cT#wo!ZQ#RXV(R%s(S*x!`%]!w#O%`%a%b%g%r&p&{'R'k'm't'w(q(u)h*o*u+b+{,P,W,Z,`-|.O.P._.u/WQ'x%hR*l'j!`%_!w#O%`%a%b%g%r&p&{'R'k'm't'w(q(u)h*o*u+b+{,P,W,Z,`-|.O.P._.u/WR'y%h!a%c!w#O%`%a%b%g%r&p&{'R'k'm't'w(q(u)h*o*u+b+{,P,W,Z,`-|.O.P._.u/WT'l%]%_$]^OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%m&d'Q'T'Z'a'd'e'{(t(w*[*^*_*e*g*i*r+n+o,p,r,{,}-d-k-l.Z.[.o.x.}/U/[/b/c$[^OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#T#V#Z#l#y$e$i${%X%Y%m&d'Q'T'Z'a'd'e'{(t(w*[*^*_*e*g*i*r+n+o,p,r,{,}-d-k-l.Z.[.o.x.}/U/[/b/c#T!lW!X#q#u#v$c$d$m$r$s$t$u$v$w$y%S%i%j%v%x%{'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/m#Z!iW!X#q#u#v$c$d$m$o$p$q$r$s$t$u$v$w$y%S%i%j%v%x%{'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/m#X!jW!X#q#u#v$c$d$m$p$q$r$s$t$u$v$w$y%S%i%j%v%x%{'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/m#V!kW!X#q#u#v$c$d$m$q$r$s$t$u$v$w$y%S%i%j%v%x%{'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/m#R!mW!X#q#u#v$c$d$m$s$t$u$v$w$y%S%i%j%v%x%{'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/m#P!nW!X#q#u#v$c$d$m$t$u$v$w$y%S%i%j%v%x%{'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/m!}!oW!X#q#u#v$c$d$m$u$v$w$y%S%i%j%v%x%{'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/m!{!pW!X#q#u#v$c$d$m$v$w$y%S%i%j%v%x%{'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/m!y!qW!X#q#u#v$c$d$m$w$y%S%i%j%v%x%{'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/m!w!rW!X#q#u#v$c$d$m$y%S%i%j%v%x%{'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/m!u!sW!X#q#u#v$c$d$m%S%i%j%v%x%{'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/mR$x!sR%R!t#e!vW!X#U#q#u#v#x#z$c$d$m$n$o$p$q$r$s$t$u$v$w$y%S%i%j%v%x%{&e'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/mQ%V!uV*h'e*i,}X%U!u'e*i,}R%Z!v#e!xW!X#U#q#u#v#x#z$c$d$m$n$o$p$q$r$s$t$u$v$w$y%S%i%j%v%x%{&e'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/m#e!{W!X#U#q#u#v#x#z$c$d$m$n$o$p$q$r$s$t$u$v$w$y%S%i%j%v%x%{&e'X'`'c'h)U*W*Y*f*w+c+e,s,u,z,|-P-n.W.X.].h.n/S/a/d/l/mQ%o!zR'|%mS%l!z%m[)m&o)n,c/O/f/nT,Y)l.ST#[a#]Q#}sS&P#a$OR(a&QW#|s#a$O&QV)W&f)Z+yQ)Y&fR+x)ZQ+v)XV.q-p.r/^Q)^&hQ+Q(`Q-X+RQ.t-sR/X.cWfOg#l%YQ)p&oQ)z&tQ,[)nR,e)xQ$RtQ&S#bQ&n$TQ(e&TQ(g&VR+W(fQ&m$RQ&s$VQ&w$WQ&z$XQ&|$YQ(d&SQ(k&XQ(n&YQ(p&ZQ(r&[Q)k&nQ+V(eQ+Y(gQ+](hR-]+WQ)a&jV-u+|-v.wQ$VwQ$WxQ$XyQ$YzQ&X#fQ&Y#gQ&Z#hQ&[#iQ(h&WX)`&j+|-v.wQ&l$RS(c&S&mQ)j&nS+U(d(eS+X(g)kS-[+V+WQ-_+YR.e-]Q)d&kV-y,Q-z.yQ)i&lQ+T(cQ,X)jQ-Z+UQ-^+XQ.d-[Q.f-_R/Y.eQ&r$VQ&v$WS(j&X&sS(m&Y&wS+[(h(kQ+_(nR-a+]Q&q$VU(i&X&r&sU+Z(h(j(kS-`+[+]R.g-aQ)p&oQ,[)nQ.T,cV/e/O/f/nQ&u$WU(l&Y&v&wS+^(m(nR-b+_Q)z&tR,e)xS)w&t)xR,b)uQ,d)wR.R,bQ&y$XS(o&Z&zR+`(pQ*Q&xR,i*OR$f!TQ']$eR*`'ZWdOg#l%YY#`d)l)u)|.SS)l&o)nS)u&t)xS)|&x*OX.S,c/O/f/nQ#X`R%y#XQ!VQR$g!VQ$j!XR'b$jQ*U'OR,o*UQ-g+jR.l-gQ+m)OR-j+mQ)Q&bS+q)Q+rR+r)RQ'n%^S*p'n,aR,a)tQ%t#RR(T%tQ'f%VR*j'fQ%n!zS'}%n(OR(O%oQ#]aR%|#]Q+O(^R-W+OQ&g#|R)[&gQ-q+vR.s-qQ.v-tR/`.vQ+})aR-w+}Q,R)dR-{,RQ)o&oS,])o,^R,^)pQ/P.TR/g/PQ)y&tS,f)y,gR,g)zQ*P&xS,j*P,kR,k*QQ'[$eS*a'[*bR*b']UhO#l%YS#oh#pR#piQjOQ&_#lR'i%YUiO#l%YR#ngR(_%}WWOg#l%YS!XUVQ#U^S#ql}Q#umQ#vnS#xpqQ#zrQ$c!RQ$d!SQ$m!^Q$n!iQ$o!jQ$p!kQ$q!lQ$r!mQ$s!nQ$t!oQ$u!pQ$v!qQ$w!rQ$y!sW%S!u'e*i,}Q%i!yS%j!z%mQ%v#TQ%x#VQ%{#ZQ&e#yS'X$e'ZU'`$i'a*eQ'c${Q'h%XQ)U&dQ*W'QQ*Y'TQ*f'dQ*w'{Q+c(tQ+e(wQ,s*[^,u*^+n-k.[.o/U/[Q,z*_Q,|*gQ-P*rQ-n+oQ.W,pQ.X,rQ.],{Q.h-dQ.n-lQ/S.ZQ/a.xQ/d.}Q/l/bR/m/cQ!YUR![VQ#tlR$`}Q$_|Q$a!OQ&^#kQ&`#sQ'O$]Q'V$bQ*Z'UQ*d'_U,m*T,n.VR,t*]R'P$]R)S&bS)O&b)PS+j(|+gQ-i+lV.j-f.k/ZQ+k(|R-e+gQ,w*^Q-m+nQ.m-kQ/T.[Q/].oQ/i/UR/k/[R#SXY%^!w%a'k't*uQ%q#OQ'p%`Q'r%bQ'v%gQ(Q%rQ)t&pQ*S&{Q*X'RU*n'm*o,`Q*v'wQ+a(qQ+d(uQ,V)hQ-c+bQ-t+{Q-x,PQ-},WQ.Q,ZQ.z-|Q.{.OQ.|.PQ/V._Q/_.uR/j/WQ%d!wQ'q%aQ*m'kQ*t'tR-R*uR$z!sR%W!uR%p!zR+w)X`eOg#l%Y&o&t)n)xT)}&x*OR)b&jR)e&kR)q&oR){&tR.U,cR*R&xR'^$e",
  nodeNames: "\u26A0 { { < ( FormatSpec None LineComment DocComment Program ImportDeclaration Attribute @ AttributeName ) ( AttributeArgs AttributeArg ArgumentName : ArithOp Integer Float String Escape } Interpolation { Char CString Escape Boolean true false null self VariableName TypeName ConstName ParenthesizedExpression , ] [ ListExpression IfExpression if LetCondition const VariableDefinition ConstDefinition TupleBinding { Block else MatchExpression match MatchBody MatchArm BindingPattern mut VariantPattern PatternArgs LiteralPattern TuplePattern => AssignStatement AssignOp ReturnStatement return BreakStatement break ContinueStatement continue ClosureExpression async ClosureParams ClosureParam TypeName QualifiedType . GenericType > < TypeArgs ? OptionalType ArrayType ; TupleType FunctionType extern fn PointerType HandleType shared weak AnyType any void UnaryExpression LogicOp ! BitOp BitOp HandleExpression AwaitExpression await BinaryExpression ArithOp ArithOp BitOp BitOp BitOp RangeOp CompareOp LogicOp LogicOp LogicOp ReturnStatement BreakStatement ContinueStatement CastExpression as MemberExpression PropertyName TupleIndex DerefOp CallExpression ArgList Argument ArgumentName Block GenericExpression TypeArgs IndexExpression StructLiteral StructLiteralBody Entry FieldName TryExpression UnwrapExpression Escape Interpolation { pub export import pkg ImportPath Namespace ImportList ImportName c link ImportAlias FunctionDeclaration unsafe FunctionName TypeParams TypeParam TypeDefinition ParamList Param own ReturnType ExternDeclaration StructDeclaration struct Implements implements StructBody FieldDeclaration EnumDeclaration enum EnumBody Variant VariantName VariantFields InterfaceDeclaration interface InterfaceBody FunctionSignature TypeAlias type TestDeclaration test VariableDeclaration var WhileStatement while ForStatement for in BreakStatement ContinueStatement AssertStatement assert DeferStatement defer UnsafeBlock SelectStatement select SelectBody SelectArm ExpressionStatement",
  maxTerm: 309,
  context: trackContext,
  nodeProps: [
    ["openedBy", 14, "(", 25, "{", 41, "[", 81, "<"],
    ["closedBy", 15, ")", 42, "]", 51, "}", 82, ">"]
  ],
  skippedNodes: [0, 7, 8],
  repeatNodeCount: 25,
  tokenData: "3a~RvXY#iYZ#w]^#ipq#iqr#|rs$Zuv$nvw${wx%bxy'kyz'pz{'u{|([|}(q}!O(v!O!P)]!P!Q)r!Q!R+s!R![-n![!]/O!]!^/T!^!_/Y!_!`/w!`!a0^!a!b0c!b!c0p!c!}0u!}#O1W#P#Q1]#Q#R1b#R#S1o#T#V1o#V#W2Q#W#o1o#o#p2k#p#q2p#q#r3V#r#s3[~#nR&X~XY#i]^#ipq#i~#|O&Y~~$RP#X~!_!`$U~$ZO']~~$`P&a~rs$c~$fPrs$i~$nO'f~~$sP'R~!_!`$v~${O&u~~%QQ'P~vw%W!_!`%]~%]O'_~~%bO&v~~%eVOY%zZw%zx#O%z#O#P&V#P;'S%z;'S;=`'e<%lO%z~%}Pwx&Q~&VOl~~&YUOY%zZ#i%z#i#j&l#j;'S%z;'S;=`'e<%lO%z~&oQwx&Q#o#p&u~&xVOY&uZw&ux#q&u#q#r%z#r;'S&u;'S;=`'_<%lO&u~'bP;=`<%l&u~'hP;=`<%l%z~'pO_~~'uO^~~'zQ&}~uv(Q!_!`(V~(VO'S~~([O&s~~(aQ'T~uv(g!_!`(l~(lO'U~~(qO&q~~(vOx~~({Q&`~uv)R!_!`)W~)WO'V~~)]O&r~~)bP!q~!O!P)e~)jP'Y~!_!`)m~)rO'Z~~)wQ'Q~!P!Q)}!_!`+n~*SWV~OY*lZq*lqr+Tr!P*l!P!Q+T!Q;'S*l;'S;=`*}<%lO*l~*qSV~OY*lZ;'S*l;'S;=`*}<%lO*l~+QP;=`<%l*l~+[SW~V~OY+TZ;'S+T;'S;=`+h<%lO+T~+kP;=`<%l+T~+sO&t~~+xZe~!O!P,k!Q![-n!d!e.S!g!h-S!q!r.b!z!{.m#R#S-n#U#V.S#X#Y-S#c#d.b#l#m.m~,nP!Q![,q~,vSf~!Q![,q!g!h-S#R#S,q#X#Y-S~-VR{|-`}!O-`!Q![-f~-cP!Q![-f~-kPf~!Q![-f~-sTe~!O!P,k!Q![-n!g!h-S#R#S-n#X#Y-S~.XRe~!Q!R.S!R!S.S#R#S.S~.gQe~!Q!Y.b#R#S.b~.rSe~!Q![.m!c!i.m#R#S.m#T#Z.m~/TOc~~/YO!y~~/_Q!t~!^!_/e!_!`/r~/jP'W~!_!`/m~/rO&y~~/wO'^~~/|Q&k~!_!`0S!`!a0X~0XO'[~~0^O!b~~0cO!s~~0hP!v~!a!b0k~0pO'a~~0uO[~~0zS&^~!Q![0u!c!}0u#R#S0u#T#o0u~1]Oz~~1bOy~~1gP'X~!_!`1j~1oO&x~~1tS&]~!Q![1o!c!}1o#R#S1o#T#o1o~2VT&]~rs2f!Q![1o!c!}1o#R#S1o#T#o1o~2kO&d~~2pO!T~~2uQ&o~!_!`2{#p#q3Q~3QO&w~~3VO'`~~3[Oi~~3aO'O~",
  tokenizers: [uniTokens, 3, new import_lr2.LocalTokenGroup("#P~RRrs[#O#Pa#o#p!y~aO'e~~dUOYvZ#iv#i#j{#j;'Sv;'S;=`!s<%lOv~{Oh~~!QPh~#o#p!T~!WVOY!TZr!Ts#q!T#q#rv#r;'S!T;'S;=`!m<%lO!T~!pP;=`<%l!T~!vP;=`<%lv~#OOk~~", 92, 248), new import_lr2.LocalTokenGroup("#]~RRrs[#O#Pm#o#p#V~_Prsb~ePrsh~mO'h~~pUOY!SZ#i!S#i#j!X#j;'S!S;'S;=`#P<%lO!S~!XO$R~~!^P$R~#o#p!a~!dVOY!aZr!as#q!a#q#r!S#r;'S!a;'S;=`!y<%lO!a~!|P;=`<%l!a~#SP;=`<%l!S~#[O$T~~", 104, 299), new import_lr2.LocalTokenGroup("y~RQrsX#O#P^~^O&f~~aSOYmZ;'Sm;'S;=`r<%lOm~rOn~~uP;=`<%lm~", 40, 251)],
  topRules: { "Program": [0, 9] },
  specialized: [{ term: 244, get: (value, stack) => specializeCap(value, stack) << 1, external: specializeCap }, { term: 243, get: (value) => spec_identifier[value] || -1 }],
  tokenPrec: 8491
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
