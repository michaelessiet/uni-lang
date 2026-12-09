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
var newline = 238;
var fieldName = 239;
var memberKw = 240;
var structBrace = 1;
var blockBrace = 2;
var genericOpen = 3;
var closureOpen = 4;
var FormatSpec = 5;
var shiftRight = 241;
var greaterEqual = 242;
var shiftRightAssign = 243;
var constIdent = 244;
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
var _while = 194;
var _for = 196;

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
var spec_identifier = { __proto__: null, true: 64, false: 66, null: 68, self: 70, if: 90, const: 94, else: 106, match: 110, mut: 118, return: 136, break: 140, continue: 144, async: 148, own: 154, fn: 182, extern: 184, shared: 190, weak: 192, any: 196, void: 198, await: 214, as: 246, pub: 290, export: 292, import: 294, pkg: 297, c: 307, link: 309, unsafe: 314, struct: 336, implements: 340, objc: 349, class: 351, enum: 358, interface: 370, type: 376, test: 380, var: 384, while: 388, for: 392, in: 394, assert: 402, defer: 406, select: 413 };
var parser = import_lr2.LRParser.deserialize({
  version: 14,
  states: "#([O$tQROOOOQP'#Cp'#CpO${O`O'#CyOOQP'#DQ'#DQOOQP'#DR'#DROOQP'#DS'#DSO&}QRO'#DTO'UQRO'#DXO*UQRO'#GuO*cQQO'#DyO*qQQO'#DwOOQP'#Ee'#EeOOQP'#Eg'#EgOOQP'#Eh'#EhO*vQRO'#EdOOQP'#Hv'#HvO,mOSO'#CsO,{OWO'#CsO-ZQRO'#CgOOQP'#Gv'#GvO-zQQO'#CfO.qQQO'#FnOOQP'#Ho'#HoO2XQRO'#HbO2fQRO'#HnO2fQRO'#HnQOQQOOOOQP'#C{'#C{O2qQRO'#DYO2xQRO'#DqO%WQRO'#DdO3YQRO'#DwO3bQRO'#EiO*vQRO'#EiO*vQRO'#EjO3iQQO'#CfO3tQRO'#JPO4PQQO'#GpO4[QQO'#FxO4gQQO'#FyO4uQQO'#GPO4gQQO'#GUO4gQQO'#G[O4gQQO'#G_O4zQQO'#GaO5SQQO'#GcO2qQRO'#GeO5bQQO'#GgOOQP'#Gj'#GjOOQP'#Gk'#GkO%WQRO'#GlO%WQRO'#GnO5sQQO'#GqOOOO'#Gx'#GxO5xO`O,59eOOQP,59e,59eO8ZQRO'#HzO8hQQO,59oO8mQRO'#DwO8rQQO,59sOOQP'#Dp'#DpO%WQRO,5:ZOOQP'#Em'#EmOOQP'#En'#EnOOQP'#Eo'#EoOOQP'#Ep'#EpOOQP'#Eq'#EqOOQP'#Er'#ErOOQP'#Es'#EsOOQP'#Et'#EtOOQP'#Eu'#EuOOQP'#Ev'#EvO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO*vQRO,5;WO8wQRO,5;WO9UQRO,5;hO9mQRO'#FRO9zQRO,5;lO=fQQO'#FWOOQP,5;q,5;qO%WQRO,5;sO>dQRO'#FZOOQP,5;t,5;tOOQP,5;x,5;xOOQP,5;y,5;yO>tQQO,5;fOOQO'#D^'#D^O?oQQO'#DzO?zQQO'#I_O@SQQO,5:eO@XQQO'#DzO@^QRO,5:cO@|QRO,5;OO%WQRO'#CvOOOO'#Gw'#GwODQOSO,59_OOQP,59_,59_O%WQRO'#FaOOOO'#HT'#HTOD`OWO,59_OOQP'#Ci'#CiODnQRO,59ROOQP-E:t-E:tOFUQQO,59QO3tQRO,5?kOFaQQO,5?kOFfQQO,5?kOFnQQO,5<dO4gQQO,5<eOFyQQO,5<kO4gQQO,5<pO4gQQO,5<vO4gQQO,5<yO4zQQO,5<{O5SQQO,5<}OGOQRO'#DbOOQP,5<Y,5<YOOQP,5=|,5=|OOQP-E;`-E;`OGVQRO,5>YOGbQRO'#H{OOQO'#H{'#H{O5SQQO'#D[O.qQQO,59tOGiQRO,5:]OGyQRO,5:OOHQQQO,5:cOHVQRO,5;TO*vQRO,5;TOKZQRO,5;UOOQP'#Fh'#FhON_QRO'#FgONpQRO,59QO3oQQO,59QO4zQQO,59QOOQO'#Fp'#FpOOQO'#Fq'#FqO! OQQO,5?kOOQP,5=[,5=[O! WQRO,5<dOOQO'#Ft'#FtO! `QQO,5<eO4gQQO,5<kO! kQQO,5<pO! vQQO,5<vO!!OQQO,5<yO.qQQO,5<{OOQO'#D_'#D_O!!WQQO'#D`OOQO'#H|'#H|O!!iQQO,5<}O.qQQO,5=PO!!qQQO,5=RO5SQQO,5=RO!!yQRO,5=WO!#WQRO,5=YO!%_QRO'#GsOOQP,5=],5=]OOOO-E:v-E:vOOQP1G/P1G/PO!%lQRO,5>fO!%vQQO,5>fOOQP1G/Z1G/ZOOQP1G/_1G/_O!&RQRO1G/uO!&uQRO1G0rO!)yQRO1G0rO!,}QRO1G0rO!0RQRO1G0rO!3VQRO1G0rO!6ZQRO1G0rO!9_QRO1G0rO!<cQRO1G0rO!?gQRO1G0rO!BkQRO1G0rOOQP'#Iw'#IwO!EoQRO1G0rOOQP1G0r1G0rO!HsQRO'#EwOOQP'#Ex'#ExOOQP'#Ey'#EyOOQP'#E}'#E}OOQP'#FO'#FOOOQP'#FP'#FPOOQP1G1S1G1SO!K}QRO'#FSOOQO'#FT'#FTO!LXQQO'#FSO!L^QQO'#IxO!LfQQO,5;mO%WQRO'#FSOGOQRO'#FUOOQP1G1W1G1WOOQP'#D|'#D|O#!SQRO'#I`O#!ZQQO'#IaO#!iQRO'#I`O>tQQO'#EVO#!pQQO'#EXO>tQQO'#E]OOQP'#I`'#I`O#!wQQO,5;rO#!|QQO'#EYO##RQQO'#EYO##WQQO'#E^O##_QQO'#EaO##mQRO1G1_O##tQRO'#F[OOQO'#F]'#F]O#$UQQO'#F[O#$ZQRO'#HSO#$kQRO'#IyO#$kQRO'#IyO#$vQQO,5;uO#${QRO1G1QO>tQQO,5:fO#(dQQO,5>yO#(rQQO,5>yOOQO1G0P1G0PO#(zQQO,5:fO#)VQRO1G/}OOQP1G/}1G/}O#*lQRO,59bOOOO-E:u-E:uOOQP1G.y1G.yO#*vQRO,5;{OOOO-E;R-E;RO#+fQRO'#ClOOQP1G.m1G.mO#+mQRO1G.lO3oQQO1G.lO4zQQO1G.lO! OQQO1G5VO3tQRO1G5VO#+{QQO1G5VO! WQRO1G2OO4gQQO1G2PO#,QQQO1G2VO! `QQO1G2PO4gQQO1G2VO! kQQO1G2[O! vQQO1G2bO#,VQQO1G2eO.qQQO1G2gO#,_QQO1G2iO#,gQQO,59|O#,lQQO,59vO#,qQRO1G/`O#1^QRO'#DfOOQP1G/j1G/jO@^QRO1G/}O#1kQRO1G0oO#4oQQO,5<RO#4wQRO,5<RO#5YQQO1G.lO#5eQRO1G.lO#5vQQO'#FrO#6XQQO'#FuO#6jQRO1G5VO#6{QQO1G5VO! OQQO1G2OO#7iQRO'#F}O>tQQO'#F{OOQP1G2P1G2PO#7vQQO1G2PO#7{QQO1G2PO#8TQQO1G2VO#8zQRO'#GWOOQP1G2[1G2[O#9XQQO1G2[O#9^QQO1G2[O#9zQRO'#G^OOQP1G2b1G2bO#:XQQO1G2bO>tQQO1G2eO#,YQQO1G2eOOQP1G2g1G2gO#:^QQO'#H}O#:fQQO,59zO%WQRO1G2iO>tQQO1G2iOOQP1G2k1G2kO%WQRO1G2mO5SQQO1G2mO#:kQQO1G2mO#:sQRO'#DQO#=PQRO'#GtO#=WQQO'#GtO#=]QRO'#HaO#=jQRO'#JXO#=jQRO'#JXO#=uQQO,5=_O5SQQO'#GtO#=zQRO,5=eO#>XQRO1G4QOOQO-E:w-E:wO#>cQRO,5;cO#?xQRO,5;nO#@PQRO,5?dO#@^QQO,5?dOOQP1G1X1G1XO#@fQRO,5;nO#@pQQO,5;pO##_QQO,5:iO=fQQO'#ESOOQP,5:k,5:kO#@uQQO,5>{O#APQQO,5>{OOQP,5:p,5:pO#A[QQO,5:qO#AgQQO,5:sO#AlQRO,5:wOOQP1G1^1G1^O#EWQQO,5:tO#EeQQO,5:tO#EjQRO,5:xO>tQQO,5:xO#IUQRO,5:{OOQP,5:{,5:{OOQP7+&y7+&yO%WQRO,5;vOOQP,5=n,5=nOOQP-E;Q-E;QO#LpQRO,5?eOOQP1G1a1G1aO#L{QQO1G0QOOQO,5=l,5=lO#MWQQO1G4eOOQO-E;O-E;OO>tQQO1G0QOOOO1G.|1G.|O#MfQQO1G.|OOOO1G1g1G1gO#MkQQO1G1gOOQO'#Cn'#CnOOQO'#Cm'#CmO#MpQQO'#CmO#MxQQO'#CmO#M}QQO'#HrO#NVQQO,59WO#5YQQO7+$WO#N[QRO7+$WO#NjQRO7+$WO#N{QRO7+*qO#6{QQO7+*qO! OQQO7+*qO3tQRO7+*qO! OQQO7+'jO! `QQO7+'kO4gQQO7+'qOOQP7+'k7+'kO#7vQQO7+'kO#7{QQO7+'kO$ ^QQO7+'qOOQP7+'v7+'vO#9XQQO7+'vO#9^QQO7+'vOOQP7+'|7+'|O#:XQQO7+'|O>tQQO7+(PO$ fQQO7+(POOQP7+(R7+(RO%WQRO7+(TO>tQQO7+(TOOQP1G/h1G/hO%WQRO1G/bO$ kQQO7+$zO$ sQQO'#DjOOQO'#Dl'#DlO$!XQQO'#DlO$!aQQO'#DmOOQO'#IQ'#IQO$!hQQO'#DgO$!sQRO'#G}O$#QQRO'#IPO$#QQRO'#IPO$#]QQO,5:QO@XQQO'#DhO$#bQRO7+%iOOQP7+%i7+%iOOQP,5=q,5=qO$$wQQO'#FiOOQP1G1m1G1mO#4oQQO1G1mOOQP-E;T-E;TOOQP'#Fm'#FmOOQP7+$W7+$WO4zQQO7+$WO$%VQQO'#FsO$%bQQO'#JQO$%jQQO,5<^O$%oQQO'#FvO$%tQQO'#JRO$%|QQO,5<aOOQO'#Fv'#FvO$&RQQO'#FvO$&ZQQO'#FwOOQP7+*q7+*qO$&bQRO7+'jO#6{QQO7+'jO$&pQRO'#JPO$&wQQO'#GOO$&|QRO'#H[O$'ZQRO'#JSO$'ZQRO'#JSO$'fQQO,5<iO3]QQO'#JPO4SQQO'#JPO$'kQQO,5<gO$'vQRO'#GSOOQP7+'q7+'qO>tQQO7+'qO$(TQQO'#GXOOQP'#GY'#GYO$(bQRO'#GXO$(pQRO'#H_O$(}QRO'#JUO$(}QRO'#JUO$)YQQO,5<rO-fQQO'#JPOOQP'#GT'#GTO$)_QRO'#H`O$)lQRO'#JWO$)lQRO'#JWO$)wQQO,5<xO$)|QRO7+(PO$*[QQO,5>iO$*mQQO,5>iOOQO1G/f1G/fO$*uQRO7+(TO$+SQQO7+(TO$+[QRO7+(XO$+cQQO7+(XO%WQRO7+(XO5SQQO7+(XO$+hQRO,5=`O%WQRO,5=`OOQP,5={,5={OOQP-E;_-E;_O$+xQRO,5?sOOQP1G2y1G2yO$,TQQO,5=`P%WQRO'#GyO$,YQRO1G1YO%WQRO1G1YOOQO,5=m,5=mO$,dQRO1G5OOOQO-E;P-E;POOQP1G1[1G1[OOQP1G0T1G0TO$,qQQO,5:nO$,vQQO,5=jO$-XQQO1G4gOOQO-E:|-E:|OOQP1G0]1G0]O%WQRO1G0]OOQP1G0_1G0_O$-cQQO'#IcO$-nQQO'#IbO>tQQO'#IcO$-vQQO1G0`O#!pQQO1G0`O$-{QRO1G0dO$1gQRO1G1bP$1tQQO'#HQO$2PQQO7+%lOOOO7+$h7+$hOOOO7+'R7+'ROOQO,59X,59XO$2[QQO,59XO$2mQRO,5>^O$2tQQO,5>^OOQP1G.r1G.rOOQP<<Gr<<GrO#5YQQO<<GrO4zQQO<<GrOOQP<<N]<<N]O$2|QRO<<N]O#6{QQO<<N]O! OQQO<<N]O$3_QRO<<KUO#6{QQO<<KUOOQP<<KV<<KVO#7vQQO<<KVO#7{QQO<<KVO$3mQQO<<K]OOQP<<K]<<K]O>tQQO<<K]OOQP<<Kb<<KbO#9XQQO<<KbOOQP<<Kh<<KhO$3uQRO<<KkO>tQQO<<KkO$4TQRO<<KoO$4bQQO<<KoO$4jQRO7+$|OOQP<<Hf<<HfO$!aQQO'#DkOOQO,5:U,5:UOOQO,5:W,5:WO$4qQQO'#IRO$4yQQO,5:XO#0]QQO'#G|O$5OQQO,5:RO$+hQRO,5:RO%WQRO,5:ROOQP,5=i,5=iOOQP-E:{-E:{O$5ZQRO,5>kOOQP1G/l1G/lOOQO,5:S,5:SO$5fQQO'#FjO$5qQQO'#JOO$5yQQO,5<TOOQP7+'X7+'XP3oQQO'#HVO$6OQRO<<GrO>tQQO,5<_O$6^QQO,5?lO$6oQQO,5?lOOQO1G1x1G1xO>tQQO,5<bO$6wQQO,5?mO$7YQQO,5?mOOQP1G1{1G1{OOQO,5<b,5<bO$7bQQO,5<bO$7gQRO,5<cO$7{QQO,5<cOOQP<<KU<<KUO$8SQQO,5<jO>tQQO,5<jOOQP,5=v,5=vOOQP-E;Y-E;YO$8XQRO,5?nOOQP1G2T1G2TO>tQQO'#HOO$8dQQO1G2RO$8lQRO'#GTO$8zQRO'#H]O$9XQRO'#JTO$9XQRO'#JTO$9dQQO,5<nO$9iQQO<<K]O$9tQRO,5<sO$:SQRO'#GZOOQP,5<s,5<sOOQP,5=y,5=yOOQP-E;]-E;]O$:eQRO,5?pOOQP1G2^1G2^OOQP,5=z,5=zOOQP-E;^-E;^O$:pQRO,5?rOOQP1G2d1G2dOOQO,5=f,5=fO$:{QQO1G4TOOQO-E:x-E:xO%WQRO<<KoOOQP<<Ks<<KsO%WQRO<<KsO$+[QRO<<KsO$;^QQO<<KsO$;cQRO'#ITOOQP'#IT'#ITOOQP1G2z1G2zOOQP'#Ds'#DsOOQP'#Du'#DuO$;pQRO1G2zO%WQRO1G2zO$;wQRO7+&tP$<RQRO'#HROOQP1G0Y1G0YO$<]QRO7+%wO$<dQQO,5>|O$<qQQO,5>|O$<yQQO,5>}O$=UQRO7+%zO$@pQQO7+%zOOQO1G.s1G.sO$@uQQO1G.sOOQO,5=p,5=pO$@}QRO1G3xOOQO-E;S-E;SOOQPAN=^AN=^O$AUQROAN=^OOQPANCwANCwO$AdQROANCwO#6{QQOANCwOOQPAN@pAN@pO$AuQROAN@pOOQPAN@qAN@qO#7vQQOAN@qOOQPAN@wAN@wO>tQQOAN@wO$9iQQOAN@wOOQPAN@|AN@|O$BTQROANAVO%WQROANAZO$BcQQO,5:VO$BhQQO,5>mO$BoQQO,5>mOOQO1G/s1G/sOOQO,5=h,5=hOOQO-E:z-E:zO$+hQRO1G/mO%WQRO1G/mOOQP1G/m1G/mO$BwQRO1G/mO$COQQO,5<UO$CZQQO,5?jO$CiQQO,5?jOOQP1G1o1G1oO#5YQQOAN=^O$CqQQO1G1yOOQO,5=t,5=tO$DPQQO1G5WOOQO-E;W-E;WO$DbQQO1G1|OOQO,5=u,5=uO$DpQQO1G5XOOQO-E;X-E;XO>tQQO1G1|O$ERQRO1G1}O>tQQO1G1}O>tQQO1G2UO$EgQRO1G2UOOQP,5=w,5=wOOQP-E;Z-E;ZO$E{QRO,5?oOOQP1G2Y1G2YO$FWQQOAN@wOOQP1G2_1G2_O$F`QRO'#GOO$FnQQO'#JVO$FvQQO,5<uP5SQQO'#GzO$F{QROANAZO$+[QROANA_OOQPANA_ANA_O%WQROANA_O$+hQRO7+(fO$GYQRO7+(fOOQP<<Ic<<IcOOQO,5=k,5=kO$GaQQO1G4hOOQO-E:}-E:}O>tQQO<<IfO$GnQRO<<IfOOQO7+$_7+$_P#+QQRO'#HUO#5YQQOG22xOOQPG29cG29cO$KYQROG29cOOQPG26[G26[OOQPG26]G26]O$9iQQOG26cO$FWQQOG26cOOQPG26cG26cO$KkQROG26uOOQO1G/q1G/qOOQO,5=g,5=gO$KxQQO1G4XOOQO-E:y-E:yOOQP7+%X7+%XO$LPQRO7+%XO$+hQRO7+%XOOQO1G1p1G1pOOQO,5=r,5=rO$LWQQO1G5UOOQO-E;U-E;UOOQPG22xG22xO>tQQO'#HXO$LfQQO7+'eP4gQQO'#HYO%WQRO7+'hP$LqQQO'#HZO$MPQQO7+'hO$M_QRO7+'iO$MsQRO7+'pO%WQRO7+'pO$NXQRO,5?qO$NjQQO,5?qOOQP1G2a1G2aOOQPG26yG26yO$+[QROG26yOOQP<<LQ<<LQO$+hQRO<<LQP$NrQQO'#HPO$N|QROAN?QO>tQQOAN?QOOQPLD(dLD(dOOQPLD.}LD.}O$FWQQOLD+}OOQPLD+}LD+}P#0]QQO'#G{O$+hQRO<<HsOOQP<<Hs<<HsP%$hQQO'#HWO%$sQQO,5=sOOQO-E;V-E;VO%%RQRO<<KSO%WQRO<<KSO%WQRO<<K[O%%]QRO<<K[OOQO,5=x,5=xO%%mQRO1G5]OOQO-E;[-E;[OOQPLD,eLD,eOOQPANAlANAlO%&OQROG24lOOQP!$( i!$( iOOQPAN>_AN>_O%)jQROAN@nO%)tQROAN@vP$F`QRO'#H^O%*UQRO1G/}O%*xQRO7+%iO@^QRO,5:cO@^QRO1G/}O%+lQQO'#DwO%WQRO'#EdO%+qQRO'#EiO%WQRO'#EiO%WQRO'#EjP*vQRO,5:ZO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%WQRO,5;WO%+xQRO,5;WO%,VQQO,5:cO%WQRO,5;TP%,[QRO1G/uO%.dQRO1G0rO%0uQRO1G0rO%3WQRO1G0rO%5iQRO1G0rO%7zQRO1G0rO%:]QRO1G0rO%<nQRO1G0rO%?PQRO1G0rO%AbQRO1G0rO%CsQRO1G0rO%FUQRO'#EwO%HmQRO,5;cO8mQRO'#Dw",
  stateData: "%In~O&`OS&aOSVOSWOS~OSXOU_O[bO_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P}O!XnO!]}O!fmO!h!QO!j!RO!loO!}tO#OvO#RpO#SqO#YZO#_rO$VcO$WcO$XsO$cuO$nwO$txO$yyO%PzO%S{O%U|O%W}O%Y!OO%[!PO%a!SO%c!TO%f!UO&WgO&^TO&dRO&eSO&gPO&h`O&kQO'X[O'Y]O'oaO~O&V&bP~P`On!VO&l!VO&m!XO~OSXOU_O_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!XnO!l![O#R0xO#S0yO#YZO#_0zO&^TO&dRO&eSO&gPO&h`O&kQO'X[O'Y]O'oaO~O^&nP~P%WOy&nP~P%WOP!{OR!xO_!vOz!zO!r!uO!t!fO!u!fO!w!}O#Y#OO#o#PO&Z!bO&[!fO&]!^O&g!aO&r!^O&v!dO&x!^O&y!^O&z!^O&{!^O&|!^O&}!^O'O!^O'P!^O'Q!^O'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO'c!eO'd!eO'e!fO'f!fO'g!fO'h!gO'i!hO'j!iO~O&V%iX&W%iXi%iX~P']O!]#UO!o#UO&d#QO^'RP~O!b#VO~OSXOU_O_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!XnO!l1hO#RpO#SqO#YZO#_rO&^TO&dRO&eSO&gPO&h`O&kQO'X[O'Y]O'oaO~Oh#YOk#XO&i#YO'n#[O~O$S#^O$U#]O'p#^O'q#[O~O&Y#`O&d#`O&e#`O~O[bO!l#eO!}#dO$VcO$WcO$c#fO~O!P#nO!]#nO#O#gO$X#cO$n#hO$t#iO$y#jO%P#kO%S#lO%U#mO%W#nO~P-fO!T#oO~OSXOU_O[bO_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P}O!XnO!]}O!fmO!h!QO!j!RO!loO!}tO#OvO#RpO#SqO#YZO#_rO$VcO$WcO$XsO$cuO$nwO$txO$yyO%PzO%S{O%U|O%W}O%Y!OO%[!PO%a!SO%c!TO%f!UO&^TO&dRO&eSO&gPO&h`O&kQO'X[O'Y]O'oaO~O&V&UX&W&UXi&UX~P.vO&WgO&V&bXi&bX~O!P#vO~P%WO&V!eX&W!eXi!eXx!eX~P%WOSXO!}#dO~O!]#|O~P*vO$Y$RO$_$SO&d$OO~O&Y$TO&d$TO&e$UO~O!T#oO!l#eO!}#dO~O!}$XO$n#hO$t#iO~OU$YO&^$YO&d$YO&e$YO~O$u$[O~O&h`O'oaO~O_$bO&^$aO&d#QO&e$aO~O_$bO!]$gO&^$aO&d#QO&e$aO~O!T$jO~On!VO&l!VO&m$mO~OP!{OR!xO_!vOz!zO!r!uO!t!fO!u!fO!w!}O#Y#OO#o#PO&Z!bO&[!fO&g!aO&v!dO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO'c!eO'd!eO'e!fO'f!fO'g!fO'h!gO'i!hO'j!iO~Ox$nO^&nXy&nX~P6TO^$pO~OSXO~Oy$qO~O!f%QO!h%RO!j%SO~P*vOU%WOe%UO&Y%TO&^TO&d%TO&eSO'W%VO~O!]%^O&X%YO^'lP~P%WOQ%_OP#taR#ta_#taz#ta!r#ta!t#ta!u#ta!w#ta#Y#ta#o#ta&V#ta&W#ta&Z#ta&[#ta&]#ta&g#ta&r#ta&v#ta&x#ta&y#ta&z#ta&{#ta&|#ta&}#ta'O#ta'P#ta'Q#ta'W#ta'Y#ta'Z#ta'[#ta']#ta'^#ta'_#ta'`#ta'a#ta'b#ta'c#ta'd#ta'e#ta'f#ta'g#ta'h#ta'i#ta'j#ta^#tax#tay#ta!T#tac#tai#taT#ta!b#ta~OU%aO_%fOz%eO!}%jO#O%kO#R%lO#S%lO#U%mO#V%hO&^%aO&d%aO&e%aO'W%gO!t'TP~Ox%rO&W%rO&X%pOi'mP~P%WOU%aO_%fOz%eO!}%jO#O%kO#R%lO#S%lO#U%mO#V%hO&^%aO&d%aO&e%aO'W%gO~Oc%wO^!nXx!nX~Ox%xO^'RX~O^%zO~O&d#QO~O!T#oO~P*vOP!{OR!xO_!vOz!zO!r!uO!w!}O#Y#OO~O!t#Wa!u#Wa#o#Wa&V#Wa&W#Wa&Z#Wa&[#Wa&]#Wa&g#Wa&r#Wa&v#Wa&x#Wa&y#Wa&z#Wa&{#Wa&|#Wa&}#Wa'O#Wa'P#Wa'Q#Wa'W#Wa'Y#Wa'Z#Wa'[#Wa']#Wa'^#Wa'_#Wa'`#Wa'a#Wa'b#Wa'c#Wa'd#Wa'e#Wa'f#Wa'g#Wa'h#Wa'i#Wa'j#Wa^#Wax#Way#Wa!T#Wac#Wai#WaT#Wa!b#Wa~P@eOh#YOk#XO&i#YO'n&QO~O$S#^O$U#]O'p#^O'q&QO~O_&TO[Za!PZa!]Za!lZa!}Za#OZa$VZa$WZa$XZa$cZa$nZa$tZa$yZa%PZa%SZa%UZa%WZa&XZaUZa&^Za&eZa~O$Y&WO$_&XO&d$OO~O!}&ZO~O!l&[O!}&ZO~O!}&]O$n&^O$t&_O~O$u&aO~Oi&bP~P`O&WgO&V&bai&ba~O!T&oX~P6TO&V!ea&W!eai!eax!ea~P6TO!T&jO~P6TO!b&lO~O!t#]a!u#]a#o#]a&V#]a&W#]a&Z#]a&[#]a&]#]a&g#]a&r#]a&v#]a&x#]a&y#]a&z#]a&{#]a&|#]a&}#]a'O#]a'P#]a'Q#]a'W#]a'Y#]a'Z#]a'[#]a']#]a'^#]a'_#]a'`#]a'a#]a'b#]a'c#]a'd#]a'e#]a'f#]a'g#]a'h#]a'i#]a'j#]a^#]ax#]ay#]a!T#]ac#]ai#]aT#]a!b#]a~P@eO!t#^a!u#^a#o#^a&V#^a&W#^a&Z#^a&[#^a&]#^a&g#^a&r#^a&v#^a&x#^a&y#^a&z#^a&{#^a&|#^a&}#^a'O#^a'P#^a'Q#^a'W#^a'Y#^a'Z#^a'[#^a']#^a'^#^a'_#^a'`#^a'a#^a'b#^a'c#^a'd#^a'e#^a'f#^a'g#^a'h#^a'i#^a'j#^a^#^ax#^ay#^a!T#^ac#^ai#^aT#^a!b#^a~P@eO!r&nO#o$ZX&V$ZX&W$ZXi$ZX~O#o&pO&VYa&WYaiYa~O_&sO!u&rO~O&Y$TO&d$TO~O!T&wO!u&rO$p&xO~O!T&}O!u&rO$p&xO~O!T'RO!u&rO~O!u&rO&r'UO~O_$bO&^$aO&d#QO&e$aO^&qP~Oc'[O&r'ZO~Ox'_O%]'^O~O&V%`a&W%`ai%`a~P6TO&V%ba&W%bai%ba~P6TOSXOU_O_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P'hO!XnO!l![O#R0xO#S0yO#YZO#_0zO&^TO&d'aO&eSO&gPO&h`O&kQO'X[O'Y]O'oaO~Ox'dO&W'dOi'{P~P!#eO^&nay&na~P%WOx'jO^&nay&na~O&V!ci&W!cii!ci^!cix!ciy!ci!T!cic!ciT!ci!b!ci~P6TO#o#PO!t#`i!u#`i&V#`i&W#`i&Z#`i&[#`i&]#`i&g#`i&r#`i&v#`i&x#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'W#`i'Y#`i'Z#`i'[#`i']#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`i^#`ix#`iy#`i!T#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO'W!`O'Z!`O'[!`O']!`O!t#`i!u#`i&V#`i&W#`i&Z#`i&[#`i&]#`i&g#`i&r#`i&v#`i&x#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'Y#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO#o#PO&g!aO'W!`O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO!t#`i!u#`i&V#`i&W#`i&Z#`i&[#`i&]#`i&r#`i&v#`i&x#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'Y#`i'a#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO#o#PO&Z!bO&g!aO'W!`O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO!t#`i!u#`i&V#`i&W#`i&[#`i&]#`i&r#`i&v#`i&x#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'Y#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO#o#PO&Z!bO&g!aO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO!t#`i!u#`i&V#`i&W#`i&[#`i&]#`i&r#`i&v#`i&x#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO#o#PO&Z!bO&g!aO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO!t#`i!u#`i&V#`i&W#`i&[#`i&]#`i&r#`i&v#`i&x#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO#o#PO&Z!bO&g!aO&v!dO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO!t#`i!u#`i&V#`i&W#`i&[#`i&]#`i&r#`i&x#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO#o#PO&Z!bO&g!aO&v!dO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO'c!eO'd!eO!t#`i!u#`i&V#`i&W#`i&[#`i&]#`i&r#`i&x#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO!t!fO!u!fO#o#PO&Z!bO&[!fO&g!aO&v!dO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO'c!eO'd!eO'e!fO'f!fO'g!fO&V#`i&W#`i&]#`i&r#`i&x#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'h#`i'i#`i'j#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO!t!fO!u!fO#o#PO&Z!bO&[!fO&g!aO&v!dO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO'c!eO'd!eO'e!fO'f!fO'g!fO'h!gO&V#`i&W#`i&]#`i&r#`i&x#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'i#`i'j#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eO!t!fO!u!fO#o#PO&Z!bO&[!fO&g!aO&v!dO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO'c!eO'd!eO'e!fO'f!fO'g!fO'h!gO'i!hO&V#`i&W#`i&]#`i&r#`i&x#`i&y#`i&z#`i&{#`i&|#`i&}#`i'O#`i'P#`i'Q#`i'j#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@eOP#kXR#kX!r#kX!t#kX!u#kX!w#kX#o#kX&V#kX&W#kX&Z#kX&[#kX&]#kX&r#kX&v#kX&x#kX&y#kX&z#kX&{#kX&|#kX&}#kX'O#kX'P#kX'Q#kX'W#kX'Z#kX'[#kX']#kX'^#kX'_#kX'`#kX'a#kX'b#kX'c#kX'd#kX'e#kX'f#kX'g#kX'h#kX'i#kX'j#kXi#kX^#kXx#kXy#kX!T#kXc#kXT#kX!b#kX~P*vO^#vXx#vX~P6TOc'mO~Ox'nO^'lX~O^'pO~O!u'tOx'SX!t'SX!w'SXP'SXR'SX_'SXz'SX#Y'SX#o'SX&V'SX&W'SX&Z'SX&['SX&]'SX&g'SX&r'SX&v'SX&x'SX&y'SX&z'SX&{'SX&|'SX&}'SX'O'SX'P'SX'Q'SX'W'SX'Y'SX'Z'SX'['SX']'SX'^'SX'_'SX'`'SX'a'SX'b'SX'c'SX'd'SX'e'SX'f'SX'g'SX'h'SX'i'SX'j'SX^'SXy'SX!z'SX!T'SXc'SXi'SXT'SX!b'SX~O!r'sO~P!LkOx'vO!w'xO!t'TX^'TX~O!r'SX~P!LkO^'TP~P>tO!t'|O~O_'}O~O!}(OO~O!](QO~P>tOU%aO&^%aO&d%aO&e%aO~Oy(TO~P6TOc(UOi$OXx$OX&W$OX~P6TOc(UO~O&X%pOi%vXx%vX&W%vX~P%WOx%rO&W%rOi'mX~Oi(YO~O!w'xOP#niR#ni_#niz#ni!r#ni!t#ni!u#ni#Y#ni#o#ni&V#ni&W#ni&Z#ni&[#ni&]#ni&g#ni&r#ni&v#ni&x#ni&y#ni&z#ni&{#ni&|#ni&}#ni'O#ni'P#ni'Q#ni'W#ni'Y#ni'Z#ni'[#ni']#ni'^#ni'_#ni'`#ni'a#ni'b#ni'c#ni'd#ni'e#ni'f#ni'g#ni'h#ni'i#ni'j#ni^#nix#niy#ni!T#nic#nii#niT#ni!b#ni~O!]#UO!o#UO&d#QO^'Ra~Ox(]O^'Ra~Oc(_O^!nax!na~O&V!ki&W!ki&]!ki&r!ki&x!ki&y!ki&z!ki&{!ki&|!ki&}!ki'O!ki'P!ki'Q!kii!ki^!kix!kiy!ki!T!kic!kiT!ki!b!ki~P6TOT(aOi(`O~P6TOT(cOi(bO~P6TOe(eOf(eO&X(dO&gPO&h`O'oaO~O^&fP~P#+QO#o(jO&VYi&WYiiYi~O!}(pO~O$u(sO~O!u&rO&r(}O~Oc)RO&r)QO~Oi)SO~O&r)TO~O!V)UOP|iR|i_|iz|i!r|i!t|i!u|i!w|i#Y|i#o|i&V|i&W|i&Z|i&[|i&]|i&g|i&r|i&v|i&x|i&y|i&z|i&{|i&||i&}|i'O|i'P|i'Q|i'W|i'Y|i'Z|i'[|i']|i'^|i'_|i'`|i'a|i'b|i'c|i'd|i'e|i'f|i'g|i'h|i'i|i'j|i^|ix|iy|i!T|ic|ii|iT|i!b|i~OU)VO_)YOe)WOf)WOl)WOpkOqkOr)WO!])aO&^TO&d#QO&eSO&gPO&h`O'oaO~Ox)]O&W)]Oi&sP~P#0]O!t#]i!u#]i#o#]i&V#]i&W#]i&Z#]i&[#]i&]#]i&g#]i&r#]i&v#]i&x#]i&y#]i&z#]i&{#]i&|#]i&}#]i'O#]i'P#]i'Q#]i'W#]i'Y#]i'Z#]i'[#]i']#]i'^#]i'_#]i'`#]i'a#]i'b#]i'c#]i'd#]i'e#]i'f#]i'g#]i'h#]i'i#]i'j#]i^#]ix#]iy#]i!T#]ic#]ii#]iT#]i!b#]i~P@eO!T)eO&d$OO~O!r)gO#o$Za&V$Za&W$Zai$Za~O&^)iO&d)iO&e)iO~O#o(jO$`)kO&VYi&WYiiYi~OU$YO&^$YO&d$YO&e$YO!t'tP~Os)rO!])sO!o)sO&d#QO^'uP~Oc)tO!T'sii'six'si&W'si~O_&sO~O[bO!l*OO!}tO$VcO$WcO$c*PO&X%pO~Ox)zO&W)zOi'vP~P#7QO!T&wO~O!T&wO$p&xO~Oc*TO!T*RO~OU*VO[bO!l*OO!}tO$VcO$WcO$c*PO&^*VO&e*VO~Ox*XO&W*XOi'xP~P#8]O!T&}O~O!T&}O$p&xO~O[bO!l*OO!}tO$VcO$WcO$c*PO~Ox*_O&W*_Oi'zP~P#9fO!T'RO~Ox*dO^&qX~O^*fO~Ox*lO%]*kO~OPtXRtX_tXztX!btX!rtX!ttX!utX!wtX#YtX#otX&ZtX&[tX&gtX&r!QX&vtX'WtX'YtX'ZtX'[tX']tX'^tX'_tX'`tX'atX'btX'ctX'dtX'etX'ftX'gtX'htX'itX'jtX~O!b*mO~P6TO&r*nO~Oi&TXx&TX&W&TX~P!#eOx'dO&W'dOi'{X~Oi*rO~O^%max%may%ma~P6TO^&niy&ni~P%WO&V#ka&W#ka&]#ka&r#ka&x#ka&y#ka&z#ka&{#ka&|#ka&}#ka'O#ka'P#ka'Q#kai#ka^#kax#kay#ka!T#kac#kaT#ka!b#ka~P6TO!]*vO~P%WO!]%^O&X%YO^'la~P%WOx*xO^'la~O^#vax#va~P6TOi*zO~O!t'Ta^'Ta~P>tOx+OO!t'Ta^'Ta~Oy+QO!w'xO!z+RO~O^+SO~O!w'xOx#Pa!t#PaP#PaR#Pa_#Paz#Pa!r#Pa!u#Pa#Y#Pa#o#Pa&V#Pa&W#Pa&Z#Pa&[#Pa&]#Pa&g#Pa&r#Pa&v#Pa&x#Pa&y#Pa&z#Pa&{#Pa&|#Pa&}#Pa'O#Pa'P#Pa'Q#Pa'W#Pa'Y#Pa'Z#Pa'[#Pa']#Pa'^#Pa'_#Pa'`#Pa'a#Pa'b#Pa'c#Pa'd#Pa'e#Pa'f#Pa'g#Pa'h#Pa'i#Pa'j#Pa^#Pay#Pa!z#Pa!T#Pac#Pai#PaT#Pa!b#Pa~O!]+VO!o+VO^'UP~P>tO_+XO~O!w'xOx#Qa!t#QaP#QaR#Qa_#Qaz#Qa!r#Qa!u#Qa#Y#Qa#o#Qa&V#Qa&W#Qa&Z#Qa&[#Qa&]#Qa&g#Qa&r#Qa&v#Qa&x#Qa&y#Qa&z#Qa&{#Qa&|#Qa&}#Qa'O#Qa'P#Qa'Q#Qa'W#Qa'Y#Qa'Z#Qa'[#Qa']#Qa'^#Qa'_#Qa'`#Qa'a#Qa'b#Qa'c#Qa'd#Qa'e#Qa'f#Qa'g#Qa'h#Qa'i#Qa'j#Qa^#Qay#Qa!z#Qa!T#Qac#Qai#QaT#Qa!b#Qa~O!r'sOx#Ta!t#Ta!w#TaP#TaR#Ta_#Taz#Ta!u#Ta#Y#Ta#o#Ta&V#Ta&W#Ta&Z#Ta&[#Ta&]#Ta&g#Ta&r#Ta&v#Ta&x#Ta&y#Ta&z#Ta&{#Ta&|#Ta&}#Ta'O#Ta'P#Ta'Q#Ta'W#Ta'Y#Ta'Z#Ta'[#Ta']#Ta'^#Ta'_#Ta'`#Ta'a#Ta'b#Ta'c#Ta'd#Ta'e#Ta'f#Ta'g#Ta'h#Ta'i#Ta'j#Ta^#Tay#Ta!z#Ta!T#Tac#Tai#TaT#Ta!b#Ta~Ox%rO&W%rOi'ma~O!w'xO^!nix!ni~O!]#UO!o#UO&d#QO^'Ri~Oi+^O~Oi+_O~Oe+`Of+`O~Oc+aO~Ox+bO^&fX~O^+dO~O#o+fO&VYq&WYqiYq~O#o+fO$`+gO&VYq&WYqiYq~Oc)tO!T'sqi'sqx'sq&W'sq~Oc+sO!T*RO~O&r+xO~O}lO!T#oO~O_+}O}!^X!b!^X&v!^X^!^Xx!^X~Oe,POf,PO~O^&uP~P#0]O},VO!b,UO&v,SO~Oi%qXx%qX&W%qX~P#0]Ox)]O&W)]Oi&sX~Oi,ZO~O&V!kq&W!kq&]!kq&r!kq&x!kq&y!kq&z!kq&{!kq&|!kq&}!kq'O!kq'P!kq'Q!kqi!kq^!kqx!kqy!kq!T!kqc!kqT!kq!b!kq~P6TO&^,]O&d,]O&e,]Oi'rP~Oc,cOx$gX!t$gX~Ox,dO!t'tX~O!t,fO~Oc,gO~Ox,hO^'uX~O^,jO~Os,kO&d#QO~O'Y,nO~P>tOc)tO&V$lq&W$lqi$lq~O&X%pO~P-fOc,qO~Oi&OXx&OX&W&OX~P#7QOx)zO&W)zOi'vX~Oi,uO~Ox,vO!w'xO!T$oa~Ox,yO&W,yOi'wP~P#7QOU*VO&^*VO&e*VO~P-fO_-POi${Xx${X&W${X~Oi&RXx&RX&W&RX~P#8]Ox*XO&W*XOi'xX~Oi-UO~Oi&SXx&SX&W&SX~P#9fOx*_O&W*_Oi'zX~Oi-YO~O!w'xO&V%Rq&W%Rqi%Rq~O_$bO&^$aO&d#QO&e$aO^&qa~Ox-[O^&qa~O&V%Vq&W%Vqi%Vq~P6TO!w'xO&r-^O~O!T#oO~P6TO%]-`O~O!T#oO!fmO!h-fO!j-gO~P*vOx'dO&W'dOi'{a~O&r-iO~O^#vix#vi~P6TO!]%^O&X%YO^'li~P%WO!t-lO~O!w'xOx%ra!t%ra^%ra!T%ra~O!t'Ti^'Ti~P>tO!w'xO^'VXx'VX~Ox-nO^'UX~O^-qO~O!w'xOx#Qi!t#QiP#QiR#Qi_#Qiz#Qi!r#Qi!u#Qi#Y#Qi#o#Qi&V#Qi&W#Qi&Z#Qi&[#Qi&]#Qi&g#Qi&r#Qi&v#Qi&x#Qi&y#Qi&z#Qi&{#Qi&|#Qi&}#Qi'O#Qi'P#Qi'Q#Qi'W#Qi'Y#Qi'Z#Qi'[#Qi']#Qi'^#Qi'_#Qi'`#Qi'a#Qi'b#Qi'c#Qi'd#Qi'e#Qi'f#Qi'g#Qi'h#Qi'i#Qi'j#Qi^#Qiy#Qi!z#Qi!T#Qic#Qii#QiT#Qi!b#Qi~Oi$Oix$Oi&W$Oi~P6TO!]#UO!o#UO&d#QO~O!w'xO^!nqx!nq~Oe-sOf-sO&gPO&h`O'oaO~O^&fa~P#+QOx-vO^&fa~Oc)tO!T'syi'syx'sy&W'sy~Oc)tO&V$ly&W$lyi$ly~Oc.SO!T*RO~O!w'xO&V%Ry&W%Ryi%Ry~O&V%Vy&W%Vyi%Vy~P6TO!w'xO&r.WO~O!T!Oq~P6TOx.YO^&uX~O^.[O~O}.`O!b._O&v,SO~Ox)]O&W)]Oi&sa~O#o.cOi$^Xx$^X~Ox.dOi'rX~Oi.fO~O#o.gO&VYy&WYyiYy~OU$YO&^$YO&d$YO&e$YO!t'ta~Ox.jO!t'ta~Os)rO!])sO!o)sO&d#QO^'ua~Ox.nO^'ua~Oc.pO~O!w'xO!T$ka&V$ka&W$kai$kax$ka~O!].rO~P>tOc.sO~Ox)zO&W)zOi'va~Ox,vO!T$oi~O!T#oOi$wXx$wX&W$wX~Oi&PXx&PX&W&PX~P#7QOx,yO&W,yOi'wX~Oi.xO~Ox,vO!T*RO!w'xO~O_-POi${ax${a&W${a~O[bO$VcO$WcO&X%pO^'yP~Ox*XO&W*XOi'xa~Ox*_O&W*_Oi'za~O_$bO&^$aO&d#QO&e$aO^&qi~O%]/SO~Oi&wXx&wX&W&wX~P']O!b/TO~P6TO^#vqx#vq~P6TO!]%^O&X%YO~P%WOy/VO~P6TO!]+VO!o+VO^'Ua~P>tOx/XO^'Ua~O!w'xO^'Vax'Va~Oc/ZOx!|q!t!|q!w!|qP!|qR!|q_!|qz!|q!r!|q!u!|q#Y!|q#o!|q&V!|q&W!|q&Z!|q&[!|q&]!|q&g!|q&r!|q&v!|q&x!|q&y!|q&z!|q&{!|q&|!|q&}!|q'O!|q'P!|q'Q!|q'W!|q'Y!|q'Z!|q'[!|q']!|q'^!|q'_!|q'`!|q'a!|q'b!|q'c!|q'd!|q'e!|q'f!|q'g!|q'h!|q'i!|q'j!|q^!|qy!|q!z!|q!T!|qi!|qT!|q!b!|q~O^/[O~Oe/]Of/]O~O^&fi~P#+QO#o/_O&VY!R&WY!RiY!R~Oc)tO!T's!Ri's!Rx's!R&W's!R~Oc)tO&V$l!R&W$l!Ri$l!R~O!w'xO&V%R!R&W%R!Ri%R!R~O^/hO~O^&ua~P#0]Ox/jO^&ua~O!b/nO~P6TO&^/oO&d/oO&e/oO~O&^,]O&d,]O&e,]Oi'ra~Ox/qOi'ra~O!w'xO'^/tOx$gi!t$gi~OU$YO&^$YO&d$YO&e$YO!t'ti~O!w'xO&r/wO^$jix$ji~Os)rO!])sO!o)sO&d#QO^'ui~O!w'xO!T$ki&V$ki&W$kii$kix$ki~O!w'xO&r/|Oi$rix$ri&W$ri^$ri~Ox,yO&W,yOi'wa~Ox,vO!T*RO~O[bO$VcO$WcO&X%pO~Ox/}O^'yX~O^0PO~O&V%V!R&W%V!Ri%V!R~P6TO!b0TO~P6TO!]+VO!o+VO^'Ui~P>tOc0WOx!|y!t!|y!w!|yP!|yR!|y_!|yz!|y!r!|y!u!|y#Y!|y#o!|y&V!|y&W!|y&Z!|y&[!|y&]!|y&g!|y&r!|y&v!|y&x!|y&y!|y&z!|y&{!|y&|!|y&}!|y'O!|y'P!|y'Q!|y'W!|y'Y!|y'Z!|y'[!|y']!|y'^!|y'_!|y'`!|y'a!|y'b!|y'c!|y'd!|y'e!|y'f!|y'g!|y'h!|y'i!|y'j!|y^!|yy!|y!z!|y!T!|yi!|yT!|y!b!|y~Oc)tO!T's!Zi's!Zx's!Z&W's!Z~O&V%V!Z&W%V!Zi%V!Z~P6TO^&ui~P#0]O!b0^O~P6TO&^,]O&d,]O&e,]Oi'ri~O'^/tOx$gq!t$gq~Os)rO!])sO!o)sO&d#QO~O!w'xO&r0dO^$jqx$jq~O!w'xO!T$kq&V$kq&W$kqi$kqx$kq~O!w'xO&r0eOi$rqx$rq&W$rq^$rq~O[bO$VcO$WcO&X%pO^'ya~Ox0hO^'ya~O!]+VO!o+VO~P>tO!w'xOx!|!R!t!|!RP!|!RR!|!R_!|!Rz!|!R!r!|!R!u!|!R#Y!|!R#o!|!R&V!|!R&W!|!R&Z!|!R&[!|!R&]!|!R&g!|!R&r!|!R&v!|!R&x!|!R&y!|!R&z!|!R&{!|!R&|!|!R&}!|!R'O!|!R'P!|!R'Q!|!R'W!|!R'Y!|!R'Z!|!R'[!|!R']!|!R'^!|!R'_!|!R'`!|!R'a!|!R'b!|!R'c!|!R'd!|!R'e!|!R'f!|!R'g!|!R'h!|!R'i!|!R'j!|!R^!|!Ry!|!R!z!|!R!T!|!Rc!|!Ri!|!RT!|!R!b!|!R~O&^,]O&d,]O&e,]O~O!w'xOx%{a!t%{a'^%{a~O^$jyx$jy~P6TOi$ryx$ry&W$ry^$ry~P6TO[bO$VcO$WcO&X%pO^'yi~O!w'xOx!|!Z!t!|!ZP!|!ZR!|!Z_!|!Zz!|!Z!r!|!Z!u!|!Z#Y!|!Z#o!|!Z&V!|!Z&W!|!Z&Z!|!Z&[!|!Z&]!|!Z&g!|!Z&r!|!Z&v!|!Z&x!|!Z&y!|!Z&z!|!Z&{!|!Z&|!|!Z&}!|!Z'O!|!Z'P!|!Z'Q!|!Z'W!|!Z'Y!|!Z'Z!|!Z'[!|!Z']!|!Z'^!|!Z'_!|!Z'`!|!Z'a!|!Z'b!|!Z'c!|!Z'd!|!Z'e!|!Z'f!|!Z'g!|!Z'h!|!Z'i!|!Z'j!|!Z^!|!Zy!|!Z!z!|!Z!T!|!Zc!|!Zi!|!ZT!|!Z!b!|!Z~O^$j!Rx$j!R~P6TOi$r!Rx$r!R&W$r!R^$r!R~P6TO^!kix!kiy!ki!T!ki&V!ki&W!kic!kii!kiT!ki!b!ki~P']O^!kqx!kqy!kq!T!kq&V!kq&W!kqc!kqi!kqT!kq!b!kq~P']O!b0tO~O!]1YO~P%WO!f1fO!h%RO!j%SO~P%WO!b0uO~OP!{OR!xO_!vOz!zO!r!uO!t!fO!u!fO!w!}O#Y#OO#o#PO&Z!bO&[!fO&g!aO&v!dO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO'c!eO'd!eO'e!fO'f!fO'g!fO'h!gO'i!hO'j!iO~Q!ci#o#PO'W!`O'Z!`O'[!`O']!`O^#`ix#`i!t#`i!u#`i&Z#`i&[#`i&g#`i&v#`i'Y#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`iy#`i!T#`i&V#`i&W#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO&g!aO'W!`O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO^#`ix#`i!t#`i!u#`i&Z#`i&[#`i&v#`i'Y#`i'a#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`iy#`i!T#`i&V#`i&W#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO&Z!bO&g!aO'W!`O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO^#`ix#`i!t#`i!u#`i&[#`i&v#`i'Y#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`iy#`i!T#`i&V#`i&W#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO&Z!bO&g!aO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO^#`ix#`i!t#`i!u#`i&[#`i&v#`i'b#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`iy#`i!T#`i&V#`i&W#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO&Z!bO&g!aO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO^#`ix#`i!t#`i!u#`i&[#`i&v#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`iy#`i!T#`i&V#`i&W#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO&Z!bO&g!aO&v!dO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO^#`ix#`i!t#`i!u#`i&[#`i'c#`i'd#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`iy#`i!T#`i&V#`i&W#`ic#`ii#`iT#`i!b#`i~P@eO#o#PO&Z!bO&g!aO&v!dO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO'c!eO'd!eO^#`ix#`i!t#`i!u#`i&[#`i'e#`i'f#`i'g#`i'h#`i'i#`i'j#`iy#`i!T#`i&V#`i&W#`ic#`ii#`iT#`i!b#`i~P@eO!t!fO!u!fO#o#PO&Z!bO&[!fO&g!aO&v!dO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO'c!eO'd!eO'e!fO'f!fO'g!fO^#`ix#`i'h#`i'i#`i'j#`iy#`i!T#`i&V#`i&W#`ic#`ii#`iT#`i!b#`i~P@eO!t!fO!u!fO#o#PO&Z!bO&[!fO&g!aO&v!dO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO'c!eO'd!eO'e!fO'f!fO'g!fO'h!gO^#`ix#`i'i#`i'j#`iy#`i!T#`i&V#`i&W#`ic#`ii#`iT#`i!b#`i~P@eO!t!fO!u!fO#o#PO&Z!bO&[!fO&g!aO&v!dO'W!`O'Y]O'Z!`O'[!`O']!`O'^!aO'_!aO'`!aO'a!bO'b!cO'c!eO'd!eO'e!fO'f!fO'g!fO'h!gO'i!hO^#`ix#`i'j#`iy#`i!T#`i&V#`i&W#`ic#`ii#`iT#`i!b#`i~P@eOP#kXR#kX^#kXx#kX!r#kX!t#kX!u#kX!w#kX#o#kX&Z#kX&[#kX&v#kX'W#kX'Z#kX'[#kX']#kX'^#kX'_#kX'`#kX'a#kX'b#kX'c#kX'd#kX'e#kX'f#kX'g#kX'h#kX'i#kX'j#kXy#kX!T#kX&V#kX&W#kXc#kXi#kXT#kX!b#kX~P%WO^#kax#kay#ka!T#ka&V#ka&W#kac#kai#kaT#ka!b#ka~P6TOWV'Z'd'c!rf'o&h&ke&d~",
  goto: "!Dy'|PPPPPPPPPP'}(TP(lPP(o(r(zP)QPP+lPP.hPP.lP0qPPPP.l3Q3Q.lPPP.l5dP7lP7p8s8sP9RP.lP:W:Z:aP:a:k:a:aP:n;V;]P:|P:|P.lP;l=zP>S?TP@RPP@|P@R@RP@R@RPP@R@RPP@RPP.lAQPAQCX.l.lP.lFqHYIoKSLcMpN{!!U!#]!$b!%e!%e!%e.lP.l!%i!%i!%i.l!%l!'W!'`!'f.l!'i.l.l!)T!*o!*u.l.lP!+XPPPPP!+]!+g!+r!+xPP!,Q!,aP!,y!-]!-i!.h!.p!/l!0Y!0b'}'}P!0zP!1d!1x'}PP!2^!2s'}P!3P!3`!3f!3m'}P!3s'}P'}P'}P'}P'}PP'}'}'}P'}P'}'}P!3}!4Q'}!4W!4y!5P!5V!5]!5c!5i!5o!5y!6a!6g!6m!6s!6}!7T!7Z!7a!7g!7m!7s!7y!8T!8_!8e!8o!8y!9TPPPPPPPPPPP!9a!9jPP!9rPPP!9uPPP!>z!?Q!?W!?xP!?{!@O!@`P!@fPPPPPPPPP!@{!AO!CX!Ce!ChPPPPPPPPPPPPPPPPPPP!Cp!Ct!CwPPPP!Cz!C}!Da!Dd!Dg!Dj!Dm!Dp!Ds!DvXfOg#o%_{cOdg#o%_&w&}'R)x)z*R*U*X*]*_,y-P.{/}0h0qR#abR&U#aQ(h&TV-u+b-v/^X(g&T+b-v/^!d^O^gpqr!j!k!l!m!n!o!p!q!r!s!t#V#o#|%Q%_&l*m,U._/T/n0T0^0t0u0{W(f&T+b-v/^`)X&j)Y)]+},S.Y/j0]Q-t+a#q0wUVlmn!O!S!T!_!v!z!{#X#]$j$n%^%r'Z'^'d'j'm'n(U)Q)T*k*n*t*v*x+R,V-^-`-i-k.W.`/S/w/|0d0e0w0x0y0z0|0}1O1P1Q1R1S1T1U1V1W1Y1f%U_OUV^glmnpqr!O!S!T!_!j!k!l!m!n!o!p!q!r!s!t!v!z!{#V#X#]#o#|$j$n%Q%^%_%r&l'Z'^'d'j'm'n(U)Q)T*k*m*n*t*v*x+R,U,V-^-`-i-k.W._.`/S/T/n/w/|0T0^0d0e0t0u0w0x0y0z0{0|0}1O1P1Q1R1S1T1U1V1W1Y1fQ$`|Q&e#mQ&q$SW(e&T+b-v/^Q(l&X`)W&j)Y)]+},S.Y/j0]Q,b)kQ-s+aR-y+gT#Y`#Z%V_OUV^glmnpqr!O!S!T!_!j!k!l!m!n!o!p!q!r!s!t!v!z!{#V#X#]#o#|$j$n%Q%^%_%r&l'Z'^'d'j'm'n(U)Q)T*k*m*n*t*v*x+R,U,V-^-`-i-k.W._.`/S/T/n/w/|0T0^0d0e0t0u0w0x0y0z0{0|0}1O1P1Q1R1S1T1U1V1W1Y1f%U_OUV^glmnpqr!O!S!T!_!j!k!l!m!n!o!p!q!r!s!t!v!z!{#V#X#]#o#|$j$n%Q%^%_%r&l'Z'^'d'j'm'n(U)Q)T*k*m*n*t*v*x+R,U,V-^-`-i-k.W._.`/S/T/n/w/|0T0^0d0e0t0u0w0x0y0z0{0|0}1O1P1Q1R1S1T1U1V1W1Y1fa)W&j)Y)]+},S.Y/j0]%U_OUV^glmnpqr!O!S!T!_!j!k!l!m!n!o!p!q!r!s!t!v!z!{#V#X#]#o#|$j$n%Q%^%_%r&l'Z'^'d'j'm'n(U)Q)T*k*m*n*t*v*x+R,U,V-^-`-i-k.W._.`/S/T/n/w/|0T0^0d0e0t0u0w0x0y0z0{0|0}1O1P1Q1R1S1T1U1V1W1Y1fQ%W!ua)V&j)Y)]+},S.Y/j0]%U_OUV^glmnpqr!O!S!T!_!j!k!l!m!n!o!p!q!r!s!t!v!z!{#V#X#]#o#|$j$n%Q%^%_%r&l'Z'^'d'j'm'n(U)Q)T*k*m*n*t*v*x+R,U,V-^-`-i-k.W._.`/S/T/n/w/|0T0^0d0e0t0u0w0x0y0z0{0|0}1O1P1Q1R1S1T1U1V1W1Y1fR+|)UT#ul!OW#RX%x(]+[h$c}!P#n#v$b$g'_'h*d*l-[/OQ%{#US'c$j'd`)Z&j)Y)]+},S.Y/j0]W)o&s,h.n/xQ,[)aR,l)si$c}!P#n#v$b$g'_'h*d*l-[/OS#pe,xQ$WuS%}#V0tQ&i#wQ'W$`Q']$eQ)P&eS)c&l0uQ+|)UQ-_*i^-d*m,U._/T/n0T0^Q/R-aQ0Q/QR0j0RR&k#yQ)_&jR,W)]a)Z&j)Y)]+},S.Y/j0]R,O)VWfOg#o%_S%}#V0tS)c&l0u_-d*m,U._/T/n0T0^X!_W-c0r0sWfOg#o%__-d*m,U._/T/n0T0^!dYO^gpqr!j!k!l!m!n!o!p!q!r!s!t#V#o#|%Q%_&l*m,U._/T/n0T0^0t0u0{S#zo1h#p0vUVlmn!O!S!T!_!v!z!{#X#]$j$n%^%r'Z'^'d'j'm'n(U)Q)T*k*n*t*v*x+R,V-^-`-i-k.W.`/S/w/|0d0e0w0x0y0z0|0}1O1P1Q1R1S1T1U1V1W1Y1fR1X![Q#SXV([%x(]+[!p%b!x#P%e%f%g%l%w&x'U'['t'v'}(Q(_(})R)t*T+O+V+X+s+x,c,g,n,q,v-n.S.p.r.s/X/Z/t0U0WQ(R%mR*{'s!p%d!x#P%e%f%g%l%w&x'U'['t'v'}(Q(_(})R)t*T+O+V+X+s+x,c,g,n,q,v-n.S.p.r.s/X/Z/t0U0WR(S%m!q%h!x#P%e%f%g%l%w&x'U'['t'v'}(Q(_(})R)t*T+O+V+X+s+x,c,g,n,q,v-n.S.p.r.s/X/Z/t0U0WT'u%b%d!d^O^gpqr!j!k!l!m!n!o!p!q!r!s!t#V#o#|%Q%_&l*m,U._/T/n0T0^0t0u0{#q0wUVlmn!O!S!T!_!v!z!{#X#]$j$n%^%r'Z'^'d'j'm'n(U)Q)T*k*n*t*v*x+R,V-^-`-i-k.W.`/S/w/|0d0e0w0x0y0z0|0}1O1P1Q1R1S1T1U1V1W1Y1f!d^O^gpqr!j!k!l!m!n!o!p!q!r!s!t#V#o#|%Q%_&l*m,U._/T/n0T0^0t0u0{n!mW$w$x$y$z${$|%O%|'l)b-c0r0s1Z#p0wUVlmn!O!S!T!_!v!z!{#X#]$j$n%^%r'Z'^'d'j'm'n(U)Q)T*k*n*t*v*x+R,V-^-`-i-k.W.`/S/w/|0d0e0w0x0y0z0|0}1O1P1Q1R1S1T1U1V1W1Y1f!{1P!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*g*i*u+Z+y+{-a-h-j-m.b/P/Q/U/g/m0R0c0f0o0p1_1`1a1b1c1d1e1gt!jW$t$u$v$w$x$y$z${$|%O%|'l)b-c0r0s1Z#R0|!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*g*i*u+Z+y+{-a-h-j-m.b/P/Q/U/g/m0R0c0f0o0p1[1]1^1_1`1a1b1c1d1e1gr!kW$u$v$w$x$y$z${$|%O%|'l)b-c0r0s1Z#P0}!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*g*i*u+Z+y+{-a-h-j-m.b/P/Q/U/g/m0R0c0f0o0p1]1^1_1`1a1b1c1d1e1gp!lW$v$w$x$y$z${$|%O%|'l)b-c0r0s1Z!}1O!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*g*i*u+Z+y+{-a-h-j-m.b/P/Q/U/g/m0R0c0f0o0p1^1_1`1a1b1c1d1e1gl!nW$x$y$z${$|%O%|'l)b-c0r0s1Z!y1Q!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*g*i*u+Z+y+{-a-h-j-m.b/P/Q/U/g/m0R0c0f0o0p1`1a1b1c1d1e1gj!oW$y$z${$|%O%|'l)b-c0r0s1Z!w1R!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*g*i*u+Z+y+{-a-h-j-m.b/P/Q/U/g/m0R0c0f0o0p1a1b1c1d1e1gh!pW$z${$|%O%|'l)b-c0r0s1Z!u1S!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*g*i*u+Z+y+{-a-h-j-m.b/P/Q/U/g/m0R0c0f0o0p1b1c1d1e1gf!qW${$|%O%|'l)b-c0r0s1Z!s1T!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*g*i*u+Z+y+{-a-h-j-m.b/P/Q/U/g/m0R0c0f0o0p1c1d1e1gd!rW$|%O%|'l)b-c0r0s1Z!q1U!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*g*i*u+Z+y+{-a-h-j-m.b/P/Q/U/g/m0R0c0f0o0p1d1e1gb!sW%O%|'l)b-c0r0s1Z!o1V!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*g*i*u+Z+y+{-a-h-j-m.b/P/Q/U/g/m0R0c0f0o0p1e1g`!tW%|'l)b-c0r0s1Z!m1W!Y#t#x#y$h$i$r%X%n%o&O&R'b'i'q*g*i*u+Z+y+{-a-h-j-m.b/P/Q/U/g/m0R0c0f0o0p1gT$}!t1WR%W!u$R!wW!Y#W#t#x#y#{#}$h$i$r$s$t$u$v$w$x$y$z${$|%O%X%n%o%|&O&R&m'b'i'l'q)b*g*i*u+Z+y+{-a-c-h-j-m.b/P/Q/U/g/m0R0c0f0o0p0r0s1Z1[1]1^1_1`1a1b1c1d1e1gQ%[!vV*w'n*x-kX%Z!v'n*x-kR%`!w$R!yW!Y#W#t#x#y#{#}$h$i$r$s$t$u$v$w$x$y$z${$|%O%X%n%o%|&O&R&m'b'i'l'q)b*g*i*u+Z+y+{-a-c-h-j-m.b/P/Q/U/g/m0R0c0f0o0p0r0s1Z1[1]1^1_1`1a1b1c1d1e1g$R!|W!Y#W#t#x#y#{#}$h$i$r$s$t$u$v$w$x$y$z${$|%O%X%n%o%|&O&R&m'b'i'l'q)b*g*i*u+Z+y+{-a-c-h-j-m.b/P/Q/U/g/m0R0c0f0o0p0r0s1Z1[1]1^1_1`1a1b1c1d1e1gQ%t!{R(V%rS%q!{%r`)y&w)z*R,y-P/}0h0qT,p)x.{T#^a#_Q$QsS&V#c$RR(k&WW$Ps#c$R&WV)d&n)g,aQ)f&nR,`)gQ,^)eV/p.d/q0`Q)j&pQ+e(jQ-x+fQ/s.gR0X/_WfOg#o%_Q)|&wQ*Z&}Q,r)zQ,{*RQ-R*XR.u,yQ$VtQ&Y#dQ&v$XQ(o&ZQ(q&]R+k(pQ$VtQ&Y#dQ(o&ZR+k(pQ&u$VQ&{$ZQ'Q$]Q'T$^Q'V$_Q(n&YQ(v&`Q(z&bQ(|&cQ)O&dQ)w&vQ+j(oQ+m(qQ+p(rR-|+kQ)m&rV.i,d.j/vQ$ZwQ$]yQ$^zQ$_{Q&`#hQ&b#jQ&c#kQ&d#lQ&|$[Q(r&^Q(w&aW)l&r,d.j/vR+q(sQ&t$VS(m&Y&uQ)v&vS+i(n(oS+l(q)wS-{+j+kQ.O+mR/a-|Q)p&sV.m,h.n/xQ)u&tQ+h(mQ,o)vQ-z+iQ-}+lQ/`-{Q/b.OR0Y/aQ&z$ZQ'P$]S(u&`&{S(y&b'QS+o(r(vQ+u(zR.Q+pQ&y$ZU(t&`&z&{U+n(r(u(vS.P+o+pR/c.QQ)|&wQ,r)zQ,{*RQ.u,yQ.|-PV0g/}0h0qQ*S&|Q+r(wS.R+q,}S/f.T.yS0[/d/eR0m0ZQ*a'RQ,{*RQ-V*_R.u,yQ'O$]U(x&b'P'QS+t(y(zR.U+uQ*Z&}R-R*XS*W&}*XR-O*UQ-Q*WR.z-OQ'S$^S({&c'TR+v(|R$k!UQ'f$jR*o'dWdOg#o%_Y#bd)x*U*].{W)x&w)z*R,yS*U&}*XS*]'R*_X.{-P/}0h0qQ#Z`R&P#ZQ!WQR$l!WQ$o!YR'k$oQ*e'XR-]*eQ.Z,QR/k.ZQ,T)[R.^,TQ)^&jS,X)^,YR,Y)_Q'w%cY+P'w,w.y/e0ZQ,w*QQ.y,}Q/e.TR0Z/dQ-o+UR/Y-oQ%y#SR(^%yQ'o%[R*y'oQ%s!{S(W%s(XR(X%tQ#_aR&S#_Q+c(hR-w+cQ&o$PR)h&oQ.e,^R/r.eQ/u.hR0b/uQ,e)mR.k,eQ,i)pR.o,iQ){&wS,s){,tR,t)|Q,z*RS.v,z.wR.w,{Q0O.|R0i0OQ*Y&}S-S*Y-TR-T*ZQ*`'RS-W*`-XR-X*aQ'e$jS*p'e*qR*q'fUhO#o%_S#rh#sR#siQjOQ&g#oR'r%_UiO#o%_R#qgR(i&TWWOg#o%_S!YUVS#W^0wS#tl!OQ#xmQ#ynW#{pq0x0yS#}r0zQ$h!SQ$i!TQ$r!_S$s!j0|Q$t!kQ$u!lQ$v!mQ$w!nQ$x!oQ$y!pQ$z!qQ${!rQ$|!sQ%O!tW%X!v'n*x-kQ%n!zS%o!{%rQ%|#VQ&O#XQ&R#]S&m#|1YS'b$j'dU'i$n'j*tQ'l%QQ'q%^Q)b&lQ*g'ZQ*i'^Q*u'mQ+Z(UQ+y)QQ+{)TQ-a*k^-c*m,U._/T/n0T0^Q-h*nQ-j*vQ-m+RQ.b,VQ/P-^Q/Q-`Q/U-iQ/g.WQ/m.`Q0R/SQ0c/wQ0f/|Q0o0dQ0p0eQ0r0tQ0s0uQ1Z0{Q1[0}Q1]1OQ1^1PQ1_1QQ1`1RQ1a1SQ1b1TQ1c1UQ1d1VQ1e1WR1g1fQ!ZUR!]VQ#wlR$e!OQ$d}Q$f!PQ&f#nQ&h#vQ'X$bQ'`$gQ*j'_Q*s'hU-Z*d-[/OR-b*lR'Y$bR)`&jS)[&j)]S,Q)Y+}Q.],SV/i.Y/j0]Q,R)YR.X+}Q-e*mQ.a,UQ/l._Q0S/TQ0_/nQ0k0TR0n0^R#TXW%c!x%f't+XQ%v#PQ'y%eQ'{%gQ(P%lQ(Z%wQ*Q&xQ*c'UQ*h'[U*}'v+O,vW+T'}-n/X0UQ+Y(QQ+](_Q+w(}Q+z)RQ,m)tQ,}*TQ-p+VQ.T+sQ.V+xQ.h,cQ.l,gQ.q,nQ.t,qQ/d.SQ/y.pQ/z.rQ/{.sQ0V/ZQ0a/tR0l0WQ%i!xQ'z%fQ*|'tR-r+XR+W'}Q+U'}V/W-n/X0UT%P!t1WR%]!vR%u!{R,_)e`eOg#o%_&w&})z*XS*^'R*_T,x*R,yR)n&rR)q&sR)}&wR,|*RR*[&}R.}-PR*b'RR'g$j",
  nodeNames: "\u26A0 { { < ( FormatSpec None LineComment DocComment Program ImportDeclaration Attribute @ AttributeName ) ( AttributeArgs AttributeArg ArgumentName : ArithOp Integer Float String Escape } Interpolation { Char CString Escape Boolean true false null self VariableName TypeName ConstName ParenthesizedExpression , ] [ ListExpression IfExpression if LetCondition const VariableDefinition ConstDefinition TupleBinding { Block else MatchExpression match MatchBody MatchArm BindingPattern mut VariantPattern PatternArgs LiteralPattern TuplePattern => AssignStatement AssignOp ReturnStatement return BreakStatement break ContinueStatement continue ClosureExpression async ClosureParams ClosureParam own TypeName QualifiedType . GenericType > < TypeArgs ? OptionalType ArrayType ; TupleType FunctionType fn extern PointerType HandleType shared weak AnyType any void UnaryExpression LogicOp ! BitOp BitOp HandleExpression AwaitExpression await BinaryExpression ArithOp ArithOp BitOp BitOp BitOp RangeOp CompareOp LogicOp LogicOp LogicOp ReturnStatement BreakStatement ContinueStatement CastExpression as MemberExpression PropertyName TupleIndex DerefOp CallExpression ArgList Argument ArgumentName Block GenericExpression TypeArgs IndexExpression StructLiteral StructLiteralBody Entry FieldName TryExpression UnwrapExpression Escape Interpolation { pub export import pkg ImportPath Namespace ImportList ImportName c link ImportAlias FunctionDeclaration unsafe FunctionName ConstructorName TypeParams TypeParam TypeDefinition ParamList Param ReturnType ExternDeclaration StructDeclaration struct Implements implements StructBody FieldDeclaration ObjcClassDeclaration objc class ObjcClassBody FunctionSignature EnumDeclaration enum EnumBody Variant VariantName VariantFields InterfaceDeclaration interface InterfaceBody TypeAlias type TestDeclaration test VariableDeclaration var WhileStatement while ForStatement for in BreakStatement ContinueStatement AssertStatement assert DeferStatement defer UnsafeBlock SelectStatement select SelectBody SelectArm ExpressionStatement",
  maxTerm: 319,
  context: trackContext,
  nodeProps: [
    ["openedBy", 14, "(", 25, "{", 41, "[", 82, "<"],
    ["closedBy", 15, ")", 42, "]", 51, "}", 83, ">"]
  ],
  skippedNodes: [0, 7, 8],
  repeatNodeCount: 27,
  tokenData: "3a~RvXY#iYZ#w]^#ipq#iqr#|rs$Zuv$nvw${wx%bxy'kyz'pz{'u{|([|}(q}!O(v!O!P)]!P!Q)r!Q!R+s!R![-n![!]/O!]!^/T!^!_/Y!_!`/w!`!a0^!a!b0c!b!c0p!c!}0u!}#O1W#P#Q1]#Q#R1b#R#S1o#T#V1o#V#W2Q#W#o1o#o#p2k#p#q2p#q#r3V#r#s3[~#nR&`~XY#i]^#ipq#i~#|O&a~~$RP#Y~!_!`$U~$ZO'f~~$`P&h~rs$c~$fPrs$i~$nO'o~~$sP'[~!_!`$v~${O&|~~%QQ'Y~vw%W!_!`%]~%]O'h~~%bO&}~~%eVOY%zZw%zx#O%z#O#P&V#P;'S%z;'S;=`'e<%lO%z~%}Pwx&Q~&VOl~~&YUOY%zZ#i%z#i#j&l#j;'S%z;'S;=`'e<%lO%z~&oQwx&Q#o#p&u~&xVOY&uZw&ux#q&u#q#r%z#r;'S&u;'S;=`'_<%lO&u~'bP;=`<%l&u~'hP;=`<%l%z~'pO_~~'uO^~~'zQ'W~uv(Q!_!`(V~(VO']~~([O&z~~(aQ'^~uv(g!_!`(l~(lO'_~~(qO&x~~(vOx~~({Q&g~uv)R!_!`)W~)WO'`~~)]O&y~~)bP!r~!O!P)e~)jP'c~!_!`)m~)rO'd~~)wQ'Z~!P!Q)}!_!`+n~*SWV~OY*lZq*lqr+Tr!P*l!P!Q+T!Q;'S*l;'S;=`*}<%lO*l~*qSV~OY*lZ;'S*l;'S;=`*}<%lO*l~+QP;=`<%l*l~+[SW~V~OY+TZ;'S+T;'S;=`+h<%lO+T~+kP;=`<%l+T~+sO&{~~+xZe~!O!P,k!Q![-n!d!e.S!g!h-S!q!r.b!z!{.m#R#S-n#U#V.S#X#Y-S#c#d.b#l#m.m~,nP!Q![,q~,vSf~!Q![,q!g!h-S#R#S,q#X#Y-S~-VR{|-`}!O-`!Q![-f~-cP!Q![-f~-kPf~!Q![-f~-sTe~!O!P,k!Q![-n!g!h-S#R#S-n#X#Y-S~.XRe~!Q!R.S!R!S.S#R#S.S~.gQe~!Q!Y.b#R#S.b~.rSe~!Q![.m!c!i.m#R#S.m#T#Z.m~/TOc~~/YO!z~~/_Q!u~!^!_/e!_!`/r~/jP'a~!_!`/m~/rO'Q~~/wO'g~~/|Q&r~!_!`0S!`!a0X~0XO'e~~0^O!b~~0cO!t~~0hP!w~!a!b0k~0pO'j~~0uO[~~0zS&e~!Q![0u!c!}0u#R#S0u#T#o0u~1]Oz~~1bOy~~1gP'b~!_!`1j~1oO'P~~1tS&d~!Q![1o!c!}1o#R#S1o#T#o1o~2VT&d~rs2f!Q![1o!c!}1o#R#S1o#T#o1o~2kO&k~~2pO!T~~2uQ&v~!_!`2{#p#q3Q~3QO'O~~3VO'i~~3[Oi~~3aO'X~",
  tokenizers: [uniTokens, 3, new import_lr2.LocalTokenGroup("#P~RRrs[#O#Pa#o#p!y~aO'n~~dUOYvZ#iv#i#j{#j;'Sv;'S;=`!s<%lOv~{Oh~~!QPh~#o#p!T~!WVOY!TZr!Ts#q!T#q#rv#r;'S!T;'S;=`!m<%lO!T~!pP;=`<%l!T~!vP;=`<%lv~#OOk~~", 92, 255), new import_lr2.LocalTokenGroup("#]~RRrs[#O#Pm#o#p#V~_Prsb~ePrsh~mO'q~~pUOY!SZ#i!S#i#j!X#j;'S!S;'S;=`#P<%lO!S~!XO$S~~!^P$S~#o#p!a~!dVOY!aZr!as#q!a#q#r!S#r;'S!a;'S;=`!y<%lO!a~!|P;=`<%l!a~#SP;=`<%l!S~#[O$U~~", 104, 308), new import_lr2.LocalTokenGroup("y~RQrsX#O#P^~^O&m~~aSOYmZ;'Sm;'S;=`r<%lOm~rOn~~uP;=`<%lm~", 40, 258)],
  topRules: { "Program": [0, 9] },
  specialized: [{ term: 251, get: (value, stack) => specializeCap(value, stack) << 1, external: specializeCap }, { term: 250, get: (value) => spec_identifier[value] || -1 }],
  tokenPrec: 10321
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
