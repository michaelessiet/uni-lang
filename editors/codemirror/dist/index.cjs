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
var newline = 233;
var fieldName = 234;
var memberKw = 235;
var structBrace = 1;
var blockBrace = 2;
var genericOpen = 3;
var closureOpen = 4;
var FormatSpec = 5;
var shiftRight = 236;
var greaterEqual = 237;
var shiftRightAssign = 238;
var constIdent = 239;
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
var _while = 190;
var _for = 192;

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
var spec_identifier = { __proto__: null, true: 64, false: 66, null: 68, self: 70, if: 90, const: 94, else: 106, match: 110, mut: 118, return: 136, break: 140, continue: 144, async: 148, own: 154, fn: 182, extern: 184, shared: 190, weak: 192, any: 196, void: 198, await: 214, as: 246, pub: 290, export: 292, import: 294, pkg: 297, c: 307, link: 309, unsafe: 314, struct: 336, implements: 340, enum: 348, interface: 360, type: 368, test: 372, var: 376, while: 380, for: 384, in: 386, assert: 394, defer: 398, select: 405 };
var parser = import_lr2.LRParser.deserialize({
  version: 14,
  states: "##vO$qQROOOOQP'#Cp'#CpO$xO`O'#CyOOQP'#DQ'#DQOOQP'#DR'#DROOQP'#DS'#DSO&zQRO'#DTO'RQRO'#DXO*RQRO'#GqO*`QQO'#DyO*nQQO'#DwOOQP'#Ee'#EeOOQP'#Eg'#EgOOQP'#Eh'#EhO*sQRO'#EdOOQP'#Hq'#HqO,jOSO'#CsO,xOWO'#CsO-WQRO'#CgOOQP'#Gr'#GrO-wQQO'#CfO.kQQO'#FnOOQP'#Hj'#HjO2OQRO'#H]O2]QRO'#HiO2]QRO'#HiQOQQOOOOQP'#C{'#C{O2hQRO'#DYO2oQRO'#DqO%TQRO'#DdO3PQRO'#DwO3XQRO'#EiO*sQRO'#EiO*sQRO'#EjO3`QQO'#CfO3kQRO'#IzO3vQQO'#GlO4RQQO'#FxO4ZQQO'#FyO4ZQQO'#GPO4ZQQO'#GVO4ZQQO'#GZO4iQQO'#G]O4qQQO'#G_O2hQRO'#GaO5PQQO'#GcOOQP'#Gf'#GfOOQP'#Gg'#GgO%TQRO'#GhO%TQRO'#GjO5bQQO'#GmOOOO'#Gt'#GtO5gO`O,59eOOQP,59e,59eO7xQRO'#HuO8VQQO,59oO8[QRO'#DwO8aQQO,59sOOQP'#Dp'#DpO%TQRO,5:ZOOQP'#Em'#EmOOQP'#En'#EnOOQP'#Eo'#EoOOQP'#Ep'#EpOOQP'#Eq'#EqOOQP'#Er'#ErOOQP'#Es'#EsOOQP'#Et'#EtOOQP'#Eu'#EuOOQP'#Ev'#EvO*sQRO,5;WO*sQRO,5;WO*sQRO,5;WO*sQRO,5;WO*sQRO,5;WO*sQRO,5;WO*sQRO,5;WO*sQRO,5;WO*sQRO,5;WO*sQRO,5;WO8fQRO,5;WO8sQRO,5;hO9[QRO'#FRO9iQRO,5;lO=TQQO'#FWOOQP,5;q,5;qO%TQRO,5;sO>RQRO'#FZOOQP,5;t,5;tOOQP,5;x,5;xOOQP,5;y,5;yO>cQQO,5;fOOQO'#D^'#D^O?^QQO'#DzO?iQQO'#IYO?qQQO,5:eO?vQQO'#DzO?{QRO,5:cO@kQRO,5;OO%TQRO'#CvOOOO'#Gs'#GsOCoOSO,59_OOQP,59_,59_O%TQRO'#FaOOOO'#HP'#HPOC}OWO,59_OOQP'#Ci'#CiOD]QRO,59ROOQP-E:p-E:pOEpQQO,59QO3kQRO,5?fOE{QQO,5?fOFQQQO,5?fOFYQQO,5<dO4ZQQO,5<eO4ZQQO,5<kO4ZQQO,5<qO4ZQQO,5<uO4iQQO,5<wO4qQQO,5<yOFbQRO'#DbOOQP,5<Y,5<YOOQP,5=w,5=wOOQP-E;Z-E;ZOFiQRO,5>TOFtQRO'#HvOOQO'#Hv'#HvO4qQQO'#D[O.kQQO,59tOF{QRO,5:]OG]QRO,5:OOGdQQO,5:cOGiQRO,5;TO*sQRO,5;TOJmQRO,5;UOOQP'#Fh'#FhOMqQRO'#FgONSQRO,59QO3fQQO,59QO4iQQO,59QOOQO'#Fp'#FpOOQO'#Fq'#FqONbQQO,5?fOOQP,5=W,5=WONjQRO,5<dOOQO'#Ft'#FtONrQQO,5<eON}QQO,5<kO! YQQO,5<qO! bQQO,5<uO.kQQO,5<wOOQO'#D_'#D_O! jQQO'#D`OOQO'#Hw'#HwO! {QQO,5<yO.kQQO,5<{O!!TQQO,5<}O4qQQO,5<}O!!]QRO,5=SO!!jQRO,5=UO!$qQRO'#GoOOQP,5=X,5=XOOOO-E:r-E:rOOQP1G/P1G/PO!%OQRO,5>aO!%YQQO,5>aOOQP1G/Z1G/ZOOQP1G/_1G/_O!%eQRO1G/uO!&XQRO1G0rO!)]QRO1G0rO!,aQRO1G0rO!/eQRO1G0rO!2iQRO1G0rO!5mQRO1G0rO!8qQRO1G0rO!;uQRO1G0rO!>yQRO1G0rO!A}QRO1G0rOOQP'#Ir'#IrO!ERQRO1G0rOOQP1G0r1G0rO!HVQRO'#EwOOQP'#Ex'#ExOOQP'#Ey'#EyOOQP'#E}'#E}OOQP'#FO'#FOOOQP'#FP'#FPOOQP1G1S1G1SO!KaQRO'#FSOOQO'#FT'#FTO!KkQQO'#FSO!KpQQO'#IsO!KxQQO,5;mO%TQRO'#FSOFbQRO'#FUOOQP1G1W1G1WOOQP'#D|'#D|O# fQRO'#IZO# mQQO'#I[O# {QRO'#IZO>cQQO'#EVO#!SQQO'#EXO>cQQO'#E]OOQP'#IZ'#IZO#!ZQQO,5;rO#!`QQO'#EYO#!eQQO'#EYO#!jQQO'#E^O#!qQQO'#EaO##PQRO1G1_O##WQRO'#F[OOQO'#F]'#F]O##hQQO'#F[O##mQRO'#HOO##}QRO'#ItO##}QRO'#ItO#$YQQO,5;uO#$_QRO1G1QO>cQQO,5:fO#'vQQO,5>tO#(UQQO,5>tOOQO1G0P1G0PO#(^QQO,5:fO#(iQRO1G/}OOQP1G/}1G/}O#*OQRO,59bOOOO-E:q-E:qOOQP1G.y1G.yO#*YQRO,5;{OOOO-E:}-E:}O#*xQRO'#ClOOQP1G.m1G.mO#+PQRO1G.lO3fQQO1G.lO4iQQO1G.lONbQQO1G5QO3kQRO1G5QO#+_QQO1G5QONjQRO1G2OO4ZQQO1G2PONrQQO1G2PON}QQO1G2VO! YQQO1G2]O#+dQQO1G2aO.kQQO1G2cO#+lQQO1G2eO#+tQQO,59|O#+yQQO,59vO#,OQRO1G/`O#0kQRO'#DfOOQP1G/j1G/jO?{QRO1G/}O#0xQRO1G0oO#3|QQO,5<RO#4UQRO,5<RO#4gQQO1G.lO#4rQRO1G.lO#5TQQO'#FrO#5fQQO'#FuO#5wQRO1G5QO#6YQQO1G5QONbQQO1G2OO#6vQRO'#F}O>cQQO'#F{OOQP1G2P1G2PO#7TQQO1G2PO#7YQQO1G2PO#8PQRO'#GROOQP1G2V1G2VO#8^QQO1G2VO#8cQQO1G2VO#9PQRO'#GXOOQP1G2]1G2]O#9^QQO1G2]O>cQQO1G2aO#+gQQO1G2aOOQP1G2c1G2cO#9cQQO'#HxO#9kQQO,59zO%TQRO1G2eO>cQQO1G2eOOQP1G2g1G2gO%TQRO1G2iO4qQQO1G2iO#9pQQO1G2iO#9xQRO'#DQO#<UQRO'#GpO#<]QQO'#GpO#<bQRO'#H[O#<oQRO'#JRO#<oQRO'#JRO#<zQQO,5=ZO4qQQO'#GpO#=PQRO,5=aO#=^QRO1G3{OOQO-E:s-E:sO#=hQRO,5;cO#>}QRO,5;nO#?UQRO,5?_O#?cQQO,5?_OOQP1G1X1G1XO#?kQRO,5;nO#?uQQO,5;pO#!qQQO,5:iO=TQQO'#ESOOQP,5:k,5:kO#?zQQO,5>vO#@UQQO,5>vOOQP,5:p,5:pO#@aQQO,5:qO#@lQQO,5:sO#@qQRO,5:wOOQP1G1^1G1^O#D]QQO,5:tO#DjQQO,5:tO#DoQRO,5:xO>cQQO,5:xO#HZQRO,5:{OOQP,5:{,5:{OOQP7+&y7+&yO%TQRO,5;vOOQP,5=j,5=jOOQP-E:|-E:|O#KuQRO,5?`OOQP1G1a1G1aO#LQQQO1G0QOOQO,5=h,5=hO#L]QQO1G4`OOQO-E:z-E:zO>cQQO1G0QOOOO1G.|1G.|O#LkQQO1G.|OOOO1G1g1G1gO#LpQQO1G1gOOQO'#Cn'#CnOOQO'#Cm'#CmO#LuQQO'#CmO#L}QQO'#CmO#MSQQO'#HmO#M[QQO,59WO#4gQQO7+$WO#MaQRO7+$WO#MoQRO7+$WO#NQQRO7+*lO#6YQQO7+*lONbQQO7+*lO3kQRO7+*lONbQQO7+'jONrQQO7+'kOOQP7+'k7+'kO#7TQQO7+'kO#7YQQO7+'kOOQP7+'q7+'qO#8^QQO7+'qO#8cQQO7+'qOOQP7+'w7+'wO#9^QQO7+'wO>cQQO7+'{O#NcQQO7+'{OOQP7+'}7+'}O%TQRO7+(PO>cQQO7+(POOQP1G/h1G/hO%TQRO1G/bO#NhQQO7+$zO#NpQQO'#DjOOQO'#Dl'#DlO$ UQQO'#DlO$ ^QQO'#DmOOQO'#H{'#H{O$ eQQO'#DgO$ pQRO'#GyO$ }QRO'#HzO$ }QRO'#HzO$!YQQO,5:QO?vQQO'#DhO$!_QRO7+%iOOQP7+%i7+%iOOQP,5=m,5=mO$#tQQO'#FiOOQP1G1m1G1mO#3|QQO1G1mOOQP-E;P-E;POOQP'#Fm'#FmOOQP7+$W7+$WO4iQQO7+$WO$$SQQO'#FsO$$_QQO'#I{O$$gQQO,5<^O$$lQQO'#FvO$$qQQO'#I|O$$yQQO,5<aOOQO'#Fv'#FvO$%OQQO'#FvO$%WQQO'#FwOOQP7+*l7+*lO$%_QRO7+'jO#6YQQO7+'jO$%mQRO'#IzO$%tQQO'#GOO$%yQRO'#HWO$&WQRO'#I}O$&WQRO'#I}O$&cQQO,5<iO3SQQO'#IzO3yQQO'#IzO$&hQQO,5<gO$&sQQO'#GSOOQP'#GT'#GTO$'QQRO'#GSO$'`QRO'#HYO$'mQRO'#JOO$'mQRO'#JOO$'xQQO,5<mO-cQQO'#IzOOQP'#GY'#GYO$'}QRO'#HZO$([QRO'#JQO$([QRO'#JQO$(gQQO,5<sO$(lQRO7+'{O$(zQQO,5>dO$)]QQO,5>dOOQO1G/f1G/fO$)eQRO7+(PO$)rQQO7+(PO$)zQRO7+(TO$*RQQO7+(TO%TQRO7+(TO4qQQO7+(TO$*WQRO,5=[O%TQRO,5=[OOQP,5=v,5=vOOQP-E;Y-E;YO$*hQRO,5?mOOQP1G2u1G2uO$*sQQO,5=[P%TQRO'#GuO$*xQRO1G1YO%TQRO1G1YOOQO,5=i,5=iO$+SQRO1G4yOOQO-E:{-E:{OOQP1G1[1G1[OOQP1G0T1G0TO$+aQQO,5:nO$+fQQO,5=fO$+wQQO1G4bOOQO-E:x-E:xOOQP1G0]1G0]O%TQRO1G0]OOQP1G0_1G0_O$,RQQO'#I^O$,^QQO'#I]O>cQQO'#I^O$,fQQO1G0`O#!SQQO1G0`O$,kQRO1G0dO$0VQRO1G1bP$0dQQO'#G|O$0oQQO7+%lOOOO7+$h7+$hOOOO7+'R7+'ROOQO,59X,59XO$0zQQO,59XO$1]QRO,5>XO$1dQQO,5>XOOQP1G.r1G.rOOQP<<Gr<<GrO#4gQQO<<GrO4iQQO<<GrOOQP<<NW<<NWO$1lQRO<<NWO#6YQQO<<NWONbQQO<<NWO$1}QRO<<KUO#6YQQO<<KUOOQP<<KV<<KVO#7TQQO<<KVO#7YQQO<<KVOOQP<<K]<<K]O#8^QQO<<K]OOQP<<Kc<<KcO$2]QRO<<KgO>cQQO<<KgO$2kQRO<<KkO$2xQQO<<KkO$3QQRO7+$|OOQP<<Hf<<HfO$ ^QQO'#DkOOQO,5:U,5:UOOQO,5:W,5:WO$3XQQO'#H|O$3aQQO,5:XO#/jQQO'#GxO$3fQQO,5:RO$*WQRO,5:RO%TQRO,5:ROOQP,5=e,5=eOOQP-E:w-E:wO$3qQRO,5>fOOQP1G/l1G/lOOQO,5:S,5:SO$3|QQO'#FjO$4XQQO'#IyO$4aQQO,5<TOOQP7+'X7+'XP3fQQO'#HRO$4fQRO<<GrO>cQQO,5<_O$4tQQO,5?gO$5VQQO,5?gOOQO1G1x1G1xO>cQQO,5<bO$5_QQO,5?hO$5pQQO,5?hOOQP1G1{1G1{OOQO,5<b,5<bO$5xQQO,5<bO$5}QRO,5<cO$6cQQO,5<cOOQP<<KU<<KUO$6jQQO,5<jO>cQQO,5<jOOQP,5=r,5=rOOQP-E;U-E;UO$6oQRO,5?iOOQP1G2T1G2TO>cQQO'#GzO$6zQQO1G2RO$7SQRO,5<nO$7bQRO'#GUOOQP,5<n,5<nOOQP,5=t,5=tOOQP-E;W-E;WO$7sQRO,5?jOOQP1G2X1G2XOOQP,5=u,5=uOOQP-E;X-E;XO$8OQRO,5?lOOQP1G2_1G2_OOQO,5=b,5=bO$8ZQQO1G4OOOQO-E:t-E:tO%TQRO<<KkOOQP<<Ko<<KoO%TQRO<<KoO$)zQRO<<KoO$8lQQO<<KoO$8qQRO'#IOOOQP'#IO'#IOOOQP1G2v1G2vOOQP'#Ds'#DsOOQP'#Du'#DuO$9OQRO1G2vO%TQRO1G2vO$9VQRO7+&tP$9aQRO'#G}OOQP1G0Y1G0YO$9kQRO7+%wO$9rQQO,5>wO$:PQQO,5>wO$:XQQO,5>xO$:dQRO7+%zO$>OQQO7+%zOOQO1G.s1G.sO$>TQQO1G.sOOQO,5=l,5=lO$>]QRO1G3sOOQO-E;O-E;OOOQPAN=^AN=^O$>dQROAN=^OOQPANCrANCrO$>rQROANCrO#6YQQOANCrOOQPAN@pAN@pO$?TQROAN@pOOQPAN@qAN@qO#7TQQOAN@qOOQPAN@wAN@wO$?cQROANARO%TQROANAVO$?qQQO,5:VO$?vQQO,5>hO$?}QQO,5>hOOQO1G/s1G/sOOQO,5=d,5=dOOQO-E:v-E:vO$*WQRO1G/mO%TQRO1G/mOOQP1G/m1G/mO$@VQRO1G/mO$@^QQO,5<UO$@iQQO,5?eO$@wQQO,5?eOOQP1G1o1G1oO#4gQQOAN=^O$APQQO1G1yOOQO,5=p,5=pO$A_QQO1G5ROOQO-E;S-E;SO$ApQQO1G1|OOQO,5=q,5=qO$BOQQO1G5SOOQO-E;T-E;TO>cQQO1G1|O$BaQRO1G1}O>cQQO1G1}O>cQQO1G2UO$BuQRO1G2UOOQP1G2Y1G2YO$CZQRO'#GOO$CiQQO'#JPO$CqQQO,5<pP4qQQO'#GvO$CvQROANAVO$)zQROANAZOOQPANAZANAZO%TQROANAZO$*WQRO7+(bO$DTQRO7+(bOOQP<<Ic<<IcOOQO,5=g,5=gO$D[QQO1G4cOOQO-E:y-E:yO>cQQO<<IfO$DiQRO<<IfOOQO7+$_7+$_P#*dQRO'#HQO#4gQQOG22xOOQPG29^G29^O$HTQROG29^OOQPG26[G26[OOQPG26]G26]O$HfQROG26qOOQO1G/q1G/qOOQO,5=c,5=cO$HsQQO1G4SOOQO-E:u-E:uOOQP7+%X7+%XO$HzQRO7+%XO$*WQRO7+%XOOQO1G1p1G1pOOQO,5=n,5=nO$IRQQO1G5POOQO-E;Q-E;QOOQPG22xG22xO>cQQO'#HTO$IaQQO7+'eP4ZQQO'#HUO%TQRO7+'hP$IlQQO'#HVO$IzQQO7+'hO$JYQRO7+'iO$JnQRO7+'pO%TQRO7+'pO$KSQRO,5?kO$KeQQO,5?kOOQP1G2[1G2[OOQPG26uG26uO$)zQROG26uOOQP<<K|<<K|O$*WQRO<<K|P$KmQQO'#G{O$KwQROAN?QO>cQQOAN?QOOQPLD(dLD(dOOQPLD.xLD.xP#/jQQO'#GwO$*WQRO<<HsOOQP<<Hs<<HsP% cQQO'#HSO% nQQO,5=oOOQO-E;R-E;RO% |QRO<<KSO%TQRO<<KSO%TQRO<<K[O%!WQRO<<K[OOQO,5=s,5=sO%!hQRO1G5VOOQO-E;V-E;VOOQPLD,aLD,aOOQPANAhANAhO%!yQROG24lOOQPAN>_AN>_O%&eQROAN@nO%&oQROAN@vP$CZQRO'#HXO%'PQRO1G/}O%'sQRO7+%iO?{QRO,5:cO?{QRO1G/}O%(gQQO'#DwO%TQRO'#EdO%(lQRO'#EiO%TQRO'#EiO%TQRO'#EjP*sQRO,5:ZO%TQRO,5;WO%TQRO,5;WO%TQRO,5;WO%TQRO,5;WO%TQRO,5;WO%TQRO,5;WO%TQRO,5;WO%TQRO,5;WO%TQRO,5;WO%TQRO,5;WO%(sQRO,5;WO%)QQQO,5:cO%TQRO,5;TP%)VQRO1G/uO%+_QRO1G0rO%-pQRO1G0rO%0RQRO1G0rO%2dQRO1G0rO%4uQRO1G0rO%7WQRO1G0rO%9iQRO1G0rO%;zQRO1G0rO%>]QRO1G0rO%@nQRO1G0rO%CPQRO'#EwO%EhQRO,5;cO8[QRO'#Dw",
  stateData: "%Fi~O&ZOS&[OSVOSWOS~OSXOU_O[bO_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P|O!XnO!]|O!fmO!h!PO!j!QO!loO!}tO#OvO#RpO#SqO#YZO#_rO$VcO$WcO$XsO$cuO$nwO$txO$zyO%OzO%Q{O%S|O%U}O%W!OO%]!RO%_!SO%b!TO&RgO&XTO&_RO&`SO&bPO&c`O&fQO'S[O'T]O'jaO~O&Q&]P~P`On!UO&g!UO&h!WO~OSXOU_O_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!XnO!l!ZO#R0UO#S0VO#YZO#_0WO&XTO&_RO&`SO&bPO&c`O&fQO'S[O'T]O'jaO~O^&iP~P%TOy&iP~P%TOP!zOR!wO_!uOz!yO!r!tO!t!eO!u!eO!w!|O#Y!}O#o#OO&U!aO&V!eO&W!]O&b!`O&m!]O&q!cO&s!]O&t!]O&u!]O&v!]O&w!]O&x!]O&y!]O&z!]O&{!]O'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO'^!dO'_!dO'`!eO'a!eO'b!eO'c!fO'd!gO'e!hO~O&Q%eX&R%eXi%eX~P'YO!]#TO!o#TO&_#PO^&|P~O!b#UO~OSXOU_O_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!XnO!l0tO#RpO#SqO#YZO#_rO&XTO&_RO&`SO&bPO&c`O&fQO'S[O'T]O'jaO~Oh#XOk#WO&d#XO'i#ZO~O$S#]O$U#[O'k#]O'l#ZO~O&T#_O&_#_O&`#_O~O[bO!l#dO!}#cO$VcO$WcO$c#eO~O!P#lO!]#lO#O#fO$X#bO$n#gO$t#hO$z#iO%O#jO%Q#kO%S#lO~P-cO!T#mO~OSXOU_O[bO_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P|O!XnO!]|O!fmO!h!PO!j!QO!loO!}tO#OvO#RpO#SqO#YZO#_rO$VcO$WcO$XsO$cuO$nwO$txO$zyO%OzO%Q{O%S|O%U}O%W!OO%]!RO%_!SO%b!TO&XTO&_RO&`SO&bPO&c`O&fQO'S[O'T]O'jaO~O&Q&PX&R&PXi&PX~P.pO&RgO&Q&]Xi&]X~O!P#tO~P%TO&Q!eX&R!eXi!eXx!eX~P%TOSXO!}#cO~O!]#zO~P*sO$Y$PO$_$QO&_#|O~O&T$RO&_$RO&`$SO~O!T#mO!l#dO!}#cO~O!}$VO$n#gO~OU$WO&X$WO&_$WO&`$WO~O&c`O'jaO~O_$_O&X$^O&_#PO&`$^O~O_$_O!]$dO&X$^O&_#PO&`$^O~O!T$gO~On!UO&g!UO&h$jO~OP!zOR!wO_!uOz!yO!r!tO!t!eO!u!eO!w!|O#Y!}O#o#OO&U!aO&V!eO&b!`O&q!cO'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO'^!dO'_!dO'`!eO'a!eO'b!eO'c!fO'd!gO'e!hO~Ox$kO^&iXy&iX~P5rO^$mO~OSXO~Oy$nO~O!f$}O!h%OO!j%PO~P*sOU%TOe%RO&T%QO&XTO&_%QO&`SO'R%SO~O!]%ZO&S%VO^'gP~P%TOQ%[OP#taR#ta_#taz#ta!r#ta!t#ta!u#ta!w#ta#Y#ta#o#ta&Q#ta&R#ta&U#ta&V#ta&W#ta&b#ta&m#ta&q#ta&s#ta&t#ta&u#ta&v#ta&w#ta&x#ta&y#ta&z#ta&{#ta'R#ta'T#ta'U#ta'V#ta'W#ta'X#ta'Y#ta'Z#ta'[#ta']#ta'^#ta'_#ta'`#ta'a#ta'b#ta'c#ta'd#ta'e#ta^#tax#tay#ta!T#tac#tai#taT#ta!b#ta~OU%^O_%cOz%bO!}%gO#O%hO#R%iO#S%iO#U%jO#V%eO&X%^O&_%^O&`%^O'R%dO!t'OP~Ox%oO&R%oO&S%mOi'hP~P%TOU%^O_%cOz%bO!}%gO#O%hO#R%iO#S%iO#U%jO#V%eO&X%^O&_%^O&`%^O'R%dO~Oc%tO^!nXx!nX~Ox%uO^&|X~O^%wO~O&_#PO~O!T#mO~P*sOP!zOR!wO_!uOz!yO!r!tO!w!|O#Y!}O~O!t#Wa!u#Wa#o#Wa&Q#Wa&R#Wa&U#Wa&V#Wa&W#Wa&b#Wa&m#Wa&q#Wa&s#Wa&t#Wa&u#Wa&v#Wa&w#Wa&x#Wa&y#Wa&z#Wa&{#Wa'R#Wa'T#Wa'U#Wa'V#Wa'W#Wa'X#Wa'Y#Wa'Z#Wa'[#Wa']#Wa'^#Wa'_#Wa'`#Wa'a#Wa'b#Wa'c#Wa'd#Wa'e#Wa^#Wax#Way#Wa!T#Wac#Wai#WaT#Wa!b#Wa~P@SOh#XOk#WO&d#XO'i%}O~O$S#]O$U#[O'k#]O'l%}O~O_&QO[Za!PZa!]Za!lZa!}Za#OZa$VZa$WZa$XZa$cZa$nZa$tZa$zZa%OZa%QZa%SZa&SZaUZa&XZa&`Za~O$Y&TO$_&UO&_#|O~O!}&WO~O!l&XO!}&WO~O!}&YO$n&ZO~Oi&]P~P`O&RgO&Q&]ai&]a~O!T&jX~P5rO&Q!ea&R!eai!eax!ea~P5rO!T&eO~P5rO!b&gO~O!t#]a!u#]a#o#]a&Q#]a&R#]a&U#]a&V#]a&W#]a&b#]a&m#]a&q#]a&s#]a&t#]a&u#]a&v#]a&w#]a&x#]a&y#]a&z#]a&{#]a'R#]a'T#]a'U#]a'V#]a'W#]a'X#]a'Y#]a'Z#]a'[#]a']#]a'^#]a'_#]a'`#]a'a#]a'b#]a'c#]a'd#]a'e#]a^#]ax#]ay#]a!T#]ac#]ai#]aT#]a!b#]a~P@SO!t#^a!u#^a#o#^a&Q#^a&R#^a&U#^a&V#^a&W#^a&b#^a&m#^a&q#^a&s#^a&t#^a&u#^a&v#^a&w#^a&x#^a&y#^a&z#^a&{#^a'R#^a'T#^a'U#^a'V#^a'W#^a'X#^a'Y#^a'Z#^a'[#^a']#^a'^#^a'_#^a'`#^a'a#^a'b#^a'c#^a'd#^a'e#^a^#^ax#^ay#^a!T#^ac#^ai#^aT#^a!b#^a~P@SO!r&iO#o$ZX&Q$ZX&R$ZXi$ZX~O#o&kO&QYa&RYaiYa~O_&nO!u&mO~O&T$RO&_$RO~O!T&rO!u&mO$p&sO~O!T&wO!u&mO$p&sO~O!T&{O!u&mO~O!u&mO&m'OO~O_$_O&X$^O&_#PO&`$^O^&lP~Oc'UO&m'TO~Ox'XO%X'WO~O&Q%[a&R%[ai%[a~P5rO&Q%^a&R%^ai%^a~P5rOSXOU_O_UOe_Of_Ol_OpkOqkOr_Os_OzVO}lO!P'bO!XnO!l!ZO#R0UO#S0VO#YZO#_0WO&XTO&_'ZO&`SO&bPO&c`O&fQO'S[O'T]O'jaO~Ox'^O&R'^Oi'uP~P!!wO^&iay&ia~P%TOx'dO^&iay&ia~O&Q!ci&R!cii!ci^!cix!ciy!ci!T!cic!ciT!ci!b!ci~P5rO#o#OO!t#`i!u#`i&Q#`i&R#`i&U#`i&V#`i&W#`i&b#`i&m#`i&q#`i&s#`i&t#`i&u#`i&v#`i&w#`i&x#`i&y#`i&z#`i&{#`i'R#`i'T#`i'U#`i'V#`i'W#`i'X#`i'Y#`i'Z#`i'[#`i']#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`i^#`ix#`iy#`i!T#`ic#`ii#`iT#`i!b#`i~P@SO#o#OO'R!_O'U!_O'V!_O'W!_O!t#`i!u#`i&Q#`i&R#`i&U#`i&V#`i&W#`i&b#`i&m#`i&q#`i&s#`i&t#`i&u#`i&v#`i&w#`i&x#`i&y#`i&z#`i&{#`i'T#`i'X#`i'Y#`i'Z#`i'[#`i']#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@SO#o#OO&b!`O'R!_O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O!t#`i!u#`i&Q#`i&R#`i&U#`i&V#`i&W#`i&m#`i&q#`i&s#`i&t#`i&u#`i&v#`i&w#`i&x#`i&y#`i&z#`i&{#`i'T#`i'[#`i']#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@SO#o#OO&U!aO&b!`O'R!_O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO!t#`i!u#`i&Q#`i&R#`i&V#`i&W#`i&m#`i&q#`i&s#`i&t#`i&u#`i&v#`i&w#`i&x#`i&y#`i&z#`i&{#`i'T#`i']#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@SO#o#OO&U!aO&b!`O'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO!t#`i!u#`i&Q#`i&R#`i&V#`i&W#`i&m#`i&q#`i&s#`i&t#`i&u#`i&v#`i&w#`i&x#`i&y#`i&z#`i&{#`i']#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@SO#o#OO&U!aO&b!`O'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO!t#`i!u#`i&Q#`i&R#`i&V#`i&W#`i&m#`i&q#`i&s#`i&t#`i&u#`i&v#`i&w#`i&x#`i&y#`i&z#`i&{#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@SO#o#OO&U!aO&b!`O&q!cO'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO!t#`i!u#`i&Q#`i&R#`i&V#`i&W#`i&m#`i&s#`i&t#`i&u#`i&v#`i&w#`i&x#`i&y#`i&z#`i&{#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@SO#o#OO&U!aO&b!`O&q!cO'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO'^!dO'_!dO!t#`i!u#`i&Q#`i&R#`i&V#`i&W#`i&m#`i&s#`i&t#`i&u#`i&v#`i&w#`i&x#`i&y#`i&z#`i&{#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@SO!t!eO!u!eO#o#OO&U!aO&V!eO&b!`O&q!cO'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO'^!dO'_!dO'`!eO'a!eO'b!eO&Q#`i&R#`i&W#`i&m#`i&s#`i&t#`i&u#`i&v#`i&w#`i&x#`i&y#`i&z#`i&{#`i'c#`i'd#`i'e#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@SO!t!eO!u!eO#o#OO&U!aO&V!eO&b!`O&q!cO'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO'^!dO'_!dO'`!eO'a!eO'b!eO'c!fO&Q#`i&R#`i&W#`i&m#`i&s#`i&t#`i&u#`i&v#`i&w#`i&x#`i&y#`i&z#`i&{#`i'd#`i'e#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@SO!t!eO!u!eO#o#OO&U!aO&V!eO&b!`O&q!cO'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO'^!dO'_!dO'`!eO'a!eO'b!eO'c!fO'd!gO&Q#`i&R#`i&W#`i&m#`i&s#`i&t#`i&u#`i&v#`i&w#`i&x#`i&y#`i&z#`i&{#`i'e#`ii#`i^#`ix#`iy#`i!T#`ic#`iT#`i!b#`i~P@SOP#kXR#kX!r#kX!t#kX!u#kX!w#kX#o#kX&Q#kX&R#kX&U#kX&V#kX&W#kX&m#kX&q#kX&s#kX&t#kX&u#kX&v#kX&w#kX&x#kX&y#kX&z#kX&{#kX'R#kX'U#kX'V#kX'W#kX'X#kX'Y#kX'Z#kX'[#kX']#kX'^#kX'_#kX'`#kX'a#kX'b#kX'c#kX'd#kX'e#kXi#kX^#kXx#kXy#kX!T#kXc#kXT#kX!b#kX~P*sO^#vXx#vX~P5rOc'gO~Ox'hO^'gX~O^'jO~O!u'nOx&}X!t&}X!w&}XP&}XR&}X_&}Xz&}X#Y&}X#o&}X&Q&}X&R&}X&U&}X&V&}X&W&}X&b&}X&m&}X&q&}X&s&}X&t&}X&u&}X&v&}X&w&}X&x&}X&y&}X&z&}X&{&}X'R&}X'T&}X'U&}X'V&}X'W&}X'X&}X'Y&}X'Z&}X'[&}X']&}X'^&}X'_&}X'`&}X'a&}X'b&}X'c&}X'd&}X'e&}X^&}Xy&}X!z&}X!T&}Xc&}Xi&}XT&}X!b&}X~O!r'mO~P!K}Ox'pO!w'rO!t'OX^'OX~O!r&}X~P!K}O^'OP~P>cO!t'vO~O_'wO~O!}'xO~O!]'zO~P>cOU%^O&X%^O&_%^O&`%^O~Oy'}O~P5rOc(OOi$OXx$OX&R$OX~P5rOc(OO~O&S%mOi%rXx%rX&R%rX~P%TOx%oO&R%oOi'hX~Oi(SO~O!w'rOP#niR#ni_#niz#ni!r#ni!t#ni!u#ni#Y#ni#o#ni&Q#ni&R#ni&U#ni&V#ni&W#ni&b#ni&m#ni&q#ni&s#ni&t#ni&u#ni&v#ni&w#ni&x#ni&y#ni&z#ni&{#ni'R#ni'T#ni'U#ni'V#ni'W#ni'X#ni'Y#ni'Z#ni'[#ni']#ni'^#ni'_#ni'`#ni'a#ni'b#ni'c#ni'd#ni'e#ni^#nix#niy#ni!T#nic#nii#niT#ni!b#ni~O!]#TO!o#TO&_#PO^&|a~Ox(VO^&|a~Oc(XO^!nax!na~O&Q!ki&R!ki&W!ki&m!ki&s!ki&t!ki&u!ki&v!ki&w!ki&x!ki&y!ki&z!ki&{!kii!ki^!kix!kiy!ki!T!kic!kiT!ki!b!ki~P5rOT(ZOi(YO~P5rOT(]Oi([O~P5rOe(_Of(_O&S(^O&bPO&c`O'jaO~O^&aP~P#*dO#o(dO&QYi&RYiiYi~O!}(jO~O!u&mO&m(uO~Oc(yO&m(xO~Oi(zO~O&m({O~O!V(|OP|iR|i_|iz|i!r|i!t|i!u|i!w|i#Y|i#o|i&Q|i&R|i&U|i&V|i&W|i&b|i&m|i&q|i&s|i&t|i&u|i&v|i&w|i&x|i&y|i&z|i&{|i'R|i'T|i'U|i'V|i'W|i'X|i'Y|i'Z|i'[|i']|i'^|i'_|i'`|i'a|i'b|i'c|i'd|i'e|i^|ix|iy|i!T|ic|ii|iT|i!b|i~OU(}O_)QOe)OOf)OOl)OOpkOqkOr)OO!])XO&XTO&_#PO&`SO&bPO&c`O'jaO~Ox)TO&R)TOi&nP~P#/jO!t#]i!u#]i#o#]i&Q#]i&R#]i&U#]i&V#]i&W#]i&b#]i&m#]i&q#]i&s#]i&t#]i&u#]i&v#]i&w#]i&x#]i&y#]i&z#]i&{#]i'R#]i'T#]i'U#]i'V#]i'W#]i'X#]i'Y#]i'Z#]i'[#]i']#]i'^#]i'_#]i'`#]i'a#]i'b#]i'c#]i'd#]i'e#]i^#]ix#]iy#]i!T#]ic#]ii#]iT#]i!b#]i~P@SO!T)]O&_#|O~O!r)_O#o$Za&Q$Za&R$Zai$Za~O&X)aO&_)aO&`)aO~O#o(dO$`)cO&QYi&RYiiYi~OU$WO&X$WO&_$WO&`$WO!t'oP~Os)jO!])kO!o)kO&_#PO^'pP~Oc)lO!T'nii'nix'ni&R'ni~O_&nO~O[bO!l)vO!}tO$VcO$WcO$c)wO&S%mO~Ox)rO&R)rOi'qP~P#6_O!T&rO~O!T&rO$p&sO~OU)zO[bO!l)vO!}tO$VcO$WcO$c)wO&X)zO&`)zO~Ox)|O&R)|Oi'rP~P#7bO!T&wO~O!T&wO$p&sO~O[bO!l)vO!}tO$VcO$WcO$c)wO~Ox*SO&R*SOi'tP~P#8kO!T&{O~Ox*XO^&lX~O^*ZO~Ox*aO%X*`O~OPtXRtX_tXztX!btX!rtX!ttX!utX!wtX#YtX#otX&UtX&VtX&btX&m!QX&qtX'RtX'TtX'UtX'VtX'WtX'XtX'YtX'ZtX'[tX']tX'^tX'_tX'`tX'atX'btX'ctX'dtX'etX~O!b*bO~P5rO&m*cO~Oi&OXx&OX&R&OX~P!!wOx'^O&R'^Oi'uX~Oi*gO~O^%iax%iay%ia~P5rO^&iiy&ii~P%TO&Q#ka&R#ka&W#ka&m#ka&s#ka&t#ka&u#ka&v#ka&w#ka&x#ka&y#ka&z#ka&{#kai#ka^#kax#kay#ka!T#kac#kaT#ka!b#ka~P5rO!]*kO~P%TO!]%ZO&S%VO^'ga~P%TOx*mO^'ga~O^#vax#va~P5rOi*oO~O!t'Oa^'Oa~P>cOx*sO!t'Oa^'Oa~Oy*uO!w'rO!z*vO~O^*wO~O!w'rOx#Pa!t#PaP#PaR#Pa_#Paz#Pa!r#Pa!u#Pa#Y#Pa#o#Pa&Q#Pa&R#Pa&U#Pa&V#Pa&W#Pa&b#Pa&m#Pa&q#Pa&s#Pa&t#Pa&u#Pa&v#Pa&w#Pa&x#Pa&y#Pa&z#Pa&{#Pa'R#Pa'T#Pa'U#Pa'V#Pa'W#Pa'X#Pa'Y#Pa'Z#Pa'[#Pa']#Pa'^#Pa'_#Pa'`#Pa'a#Pa'b#Pa'c#Pa'd#Pa'e#Pa^#Pay#Pa!z#Pa!T#Pac#Pai#PaT#Pa!b#Pa~O!]*zO!o*zO^'PP~P>cO_*|O~O!w'rOx#Qa!t#QaP#QaR#Qa_#Qaz#Qa!r#Qa!u#Qa#Y#Qa#o#Qa&Q#Qa&R#Qa&U#Qa&V#Qa&W#Qa&b#Qa&m#Qa&q#Qa&s#Qa&t#Qa&u#Qa&v#Qa&w#Qa&x#Qa&y#Qa&z#Qa&{#Qa'R#Qa'T#Qa'U#Qa'V#Qa'W#Qa'X#Qa'Y#Qa'Z#Qa'[#Qa']#Qa'^#Qa'_#Qa'`#Qa'a#Qa'b#Qa'c#Qa'd#Qa'e#Qa^#Qay#Qa!z#Qa!T#Qac#Qai#QaT#Qa!b#Qa~O!r'mOx#Ta!t#Ta!w#TaP#TaR#Ta_#Taz#Ta!u#Ta#Y#Ta#o#Ta&Q#Ta&R#Ta&U#Ta&V#Ta&W#Ta&b#Ta&m#Ta&q#Ta&s#Ta&t#Ta&u#Ta&v#Ta&w#Ta&x#Ta&y#Ta&z#Ta&{#Ta'R#Ta'T#Ta'U#Ta'V#Ta'W#Ta'X#Ta'Y#Ta'Z#Ta'[#Ta']#Ta'^#Ta'_#Ta'`#Ta'a#Ta'b#Ta'c#Ta'd#Ta'e#Ta^#Tay#Ta!z#Ta!T#Tac#Tai#TaT#Ta!b#Ta~Ox%oO&R%oOi'ha~O!w'rO^!nix!ni~O!]#TO!o#TO&_#PO^&|i~Oi+RO~Oi+SO~Oe+TOf+TO~Oc+UO~Ox+VO^&aX~O^+XO~O#o+ZO&QYq&RYqiYq~O#o+ZO$`+[O&QYq&RYqiYq~Oc)lO!T'nqi'nqx'nq&R'nq~O&m+jO~O}lO!T#mO~O_+oO}!^X!b!^X&q!^X^!^Xx!^X~Oe+qOf+qO~O^&pP~P#/jO}+wO!b+vO&q+tO~Oi%mXx%mX&R%mX~P#/jOx)TO&R)TOi&nX~Oi+{O~O&Q!kq&R!kq&W!kq&m!kq&s!kq&t!kq&u!kq&v!kq&w!kq&x!kq&y!kq&z!kq&{!kqi!kq^!kqx!kqy!kq!T!kqc!kqT!kq!b!kq~P5rO&X+}O&_+}O&`+}Oi'mP~Oc,TOx$gX!t$gX~Ox,UO!t'oX~O!t,WO~Oc,XO~Ox,YO^'pX~O^,[O~Os,]O&_#PO~O'T,`O~P>cOc)lO&Q$lq&R$lqi$lq~O&S%mO~P-cOc,cO~Oi%zXx%zX&R%zX~P#6_Ox)rO&R)rOi'qX~Oi,gO~Ox,hO!w'rO!T$oa~OU)zO&X)zO&`)zO~P-cO_,kOi$vXx$vX&R$vX~Oi%|Xx%|X&R%|X~P#7bOx)|O&R)|Oi'rX~Oi,pO~Oi%}Xx%}X&R%}X~P#8kOx*SO&R*SOi'tX~Oi,tO~O!w'rO&Q$}q&R$}qi$}q~O_$_O&X$^O&_#PO&`$^O^&la~Ox,vO^&la~O&Q%Rq&R%Rqi%Rq~P5rO!w'rO&m,xO~O!T#mO~P5rO%X,zO~O!T#mO!fmO!h-QO!j-RO~P*sOx'^O&R'^Oi'ua~O&m-TO~O^#vix#vi~P5rO!]%ZO&S%VO^'gi~P%TO!t-WO~O!w'rOx%na!t%na^%na!T%na~O!t'Oi^'Oi~P>cO!w'rO^'QXx'QX~Ox-YO^'PX~O^-]O~O!w'rOx#Qi!t#QiP#QiR#Qi_#Qiz#Qi!r#Qi!u#Qi#Y#Qi#o#Qi&Q#Qi&R#Qi&U#Qi&V#Qi&W#Qi&b#Qi&m#Qi&q#Qi&s#Qi&t#Qi&u#Qi&v#Qi&w#Qi&x#Qi&y#Qi&z#Qi&{#Qi'R#Qi'T#Qi'U#Qi'V#Qi'W#Qi'X#Qi'Y#Qi'Z#Qi'[#Qi']#Qi'^#Qi'_#Qi'`#Qi'a#Qi'b#Qi'c#Qi'd#Qi'e#Qi^#Qiy#Qi!z#Qi!T#Qic#Qii#QiT#Qi!b#Qi~Oi$Oix$Oi&R$Oi~P5rO!]#TO!o#TO&_#PO~O!w'rO^!nqx!nq~Oe-_Of-_O&bPO&c`O'jaO~O^&aa~P#*dOx-bO^&aa~Oc)lO!T'nyi'nyx'ny&R'ny~Oc)lO&Q$ly&R$lyi$ly~O!w'rO&Q$}y&R$}yi$}y~O&Q%Ry&R%Ryi%Ry~P5rO!w'rO&m-oO~O!T!Oq~P5rOx-qO^&pX~O^-sO~O}-wO!b-vO&q+tO~Ox)TO&R)TOi&na~O#o-zOi$^Xx$^X~Ox-{Oi'mX~Oi-}O~O#o.OO&QYy&RYyiYy~OU$WO&X$WO&_$WO&`$WO!t'oa~Ox.RO!t'oa~Os)jO!])kO!o)kO&_#PO^'pa~Ox.VO^'pa~Oc.XO~O!w'rO!T$ka&Q$ka&R$kai$kax$ka~O!].ZO~P>cOc.[O~Ox)rO&R)rOi'qa~Ox,hO!T$oi~O_,kOi$vax$va&R$va~O[bO$VcO$WcO&S%mO^'sP~Ox)|O&R)|Oi'ra~Ox*SO&R*SOi'ta~O_$_O&X$^O&_#PO&`$^O^&li~O%X.fO~Oi&rXx&rX&R&rX~P'YO!b.gO~P5rO^#vqx#vq~P5rO!]%ZO&S%VO~P%TOy.iO~P5rO!]*zO!o*zO^'Pa~P>cOx.kO^'Pa~O!w'rO^'Qax'Qa~Oc.mOx!|q!t!|q!w!|qP!|qR!|q_!|qz!|q!r!|q!u!|q#Y!|q#o!|q&Q!|q&R!|q&U!|q&V!|q&W!|q&b!|q&m!|q&q!|q&s!|q&t!|q&u!|q&v!|q&w!|q&x!|q&y!|q&z!|q&{!|q'R!|q'T!|q'U!|q'V!|q'W!|q'X!|q'Y!|q'Z!|q'[!|q']!|q'^!|q'_!|q'`!|q'a!|q'b!|q'c!|q'd!|q'e!|q^!|qy!|q!z!|q!T!|qi!|qT!|q!b!|q~O^.nO~Oe.oOf.oO~O^&ai~P#*dO#o.qO&QY!R&RY!RiY!R~Oc)lO!T'n!Ri'n!Rx'n!R&R'n!R~Oc)lO&Q$l!R&R$l!Ri$l!R~O!w'rO&Q$}!R&R$}!Ri$}!R~O^.wO~O^&pa~P#/jOx.yO^&pa~O!b.}O~P5rO&X/OO&_/OO&`/OO~O&X+}O&_+}O&`+}Oi'ma~Ox/QOi'ma~O!w'rO'X/TOx$gi!t$gi~OU$WO&X$WO&_$WO&`$WO!t'oi~O!w'rO&m/WO^$jix$ji~Os)jO!])kO!o)kO&_#PO^'pi~O!w'rO!T$ki&Q$ki&R$kii$kix$ki~O!w'rO&m/]Oi$rix$ri&R$ri^$ri~O[bO$VcO$WcO&S%mO~Ox/^O^'sX~O^/`O~O&Q%R!R&R%R!Ri%R!R~P5rO!b/dO~P5rO!]*zO!o*zO^'Pi~P>cOc/gOx!|y!t!|y!w!|yP!|yR!|y_!|yz!|y!r!|y!u!|y#Y!|y#o!|y&Q!|y&R!|y&U!|y&V!|y&W!|y&b!|y&m!|y&q!|y&s!|y&t!|y&u!|y&v!|y&w!|y&x!|y&y!|y&z!|y&{!|y'R!|y'T!|y'U!|y'V!|y'W!|y'X!|y'Y!|y'Z!|y'[!|y']!|y'^!|y'_!|y'`!|y'a!|y'b!|y'c!|y'd!|y'e!|y^!|yy!|y!z!|y!T!|yi!|yT!|y!b!|y~Oc)lO!T'n!Zi'n!Zx'n!Z&R'n!Z~O&Q%R!Z&R%R!Zi%R!Z~P5rO^&pi~P#/jO!b/kO~P5rO&X+}O&_+}O&`+}Oi'mi~O'X/TOx$gq!t$gq~Os)jO!])kO!o)kO&_#PO~O!w'rO&m/qO^$jqx$jq~O!w'rO!T$kq&Q$kq&R$kqi$kqx$kq~O!w'rO&m/rOi$rqx$rq&R$rq^$rq~O[bO$VcO$WcO&S%mO^'sa~Ox/uO^'sa~O!]*zO!o*zO~P>cO!w'rOx!|!R!t!|!RP!|!RR!|!R_!|!Rz!|!R!r!|!R!u!|!R#Y!|!R#o!|!R&Q!|!R&R!|!R&U!|!R&V!|!R&W!|!R&b!|!R&m!|!R&q!|!R&s!|!R&t!|!R&u!|!R&v!|!R&w!|!R&x!|!R&y!|!R&z!|!R&{!|!R'R!|!R'T!|!R'U!|!R'V!|!R'W!|!R'X!|!R'Y!|!R'Z!|!R'[!|!R']!|!R'^!|!R'_!|!R'`!|!R'a!|!R'b!|!R'c!|!R'd!|!R'e!|!R^!|!Ry!|!R!z!|!R!T!|!Rc!|!Ri!|!RT!|!R!b!|!R~O&X+}O&_+}O&`+}O~O!w'rOx%wa!t%wa'X%wa~O^$jyx$jy~P5rOi$ryx$ry&R$ry^$ry~P5rO[bO$VcO$WcO&S%mO^'si~O!w'rOx!|!Z!t!|!ZP!|!ZR!|!Z_!|!Zz!|!Z!r!|!Z!u!|!Z#Y!|!Z#o!|!Z&Q!|!Z&R!|!Z&U!|!Z&V!|!Z&W!|!Z&b!|!Z&m!|!Z&q!|!Z&s!|!Z&t!|!Z&u!|!Z&v!|!Z&w!|!Z&x!|!Z&y!|!Z&z!|!Z&{!|!Z'R!|!Z'T!|!Z'U!|!Z'V!|!Z'W!|!Z'X!|!Z'Y!|!Z'Z!|!Z'[!|!Z']!|!Z'^!|!Z'_!|!Z'`!|!Z'a!|!Z'b!|!Z'c!|!Z'd!|!Z'e!|!Z^!|!Zy!|!Z!z!|!Z!T!|!Zc!|!Zi!|!ZT!|!Z!b!|!Z~O^$j!Rx$j!R~P5rOi$r!Rx$r!R&R$r!R^$r!R~P5rO^!kix!kiy!ki!T!ki&Q!ki&R!kic!kii!kiT!ki!b!ki~P'YO^!kqx!kqy!kq!T!kq&Q!kq&R!kqc!kqi!kqT!kq!b!kq~P'YO!b0QO~O!]0fO~P%TO!f0rO!h%OO!j%PO~P%TO!b0RO~OP!zOR!wO_!uOz!yO!r!tO!t!eO!u!eO!w!|O#Y!}O#o#OO&U!aO&V!eO&b!`O&q!cO'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO'^!dO'_!dO'`!eO'a!eO'b!eO'c!fO'd!gO'e!hO~Q!ci#o#OO'R!_O'U!_O'V!_O'W!_O^#`ix#`i!t#`i!u#`i&U#`i&V#`i&b#`i&q#`i'T#`i'X#`i'Y#`i'Z#`i'[#`i']#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`iy#`i!T#`i&Q#`i&R#`ic#`ii#`iT#`i!b#`i~P@SO#o#OO&b!`O'R!_O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O^#`ix#`i!t#`i!u#`i&U#`i&V#`i&q#`i'T#`i'[#`i']#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`iy#`i!T#`i&Q#`i&R#`ic#`ii#`iT#`i!b#`i~P@SO#o#OO&U!aO&b!`O'R!_O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO^#`ix#`i!t#`i!u#`i&V#`i&q#`i'T#`i']#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`iy#`i!T#`i&Q#`i&R#`ic#`ii#`iT#`i!b#`i~P@SO#o#OO&U!aO&b!`O'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO^#`ix#`i!t#`i!u#`i&V#`i&q#`i']#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`iy#`i!T#`i&Q#`i&R#`ic#`ii#`iT#`i!b#`i~P@SO#o#OO&U!aO&b!`O'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO^#`ix#`i!t#`i!u#`i&V#`i&q#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`iy#`i!T#`i&Q#`i&R#`ic#`ii#`iT#`i!b#`i~P@SO#o#OO&U!aO&b!`O&q!cO'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO^#`ix#`i!t#`i!u#`i&V#`i'^#`i'_#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`iy#`i!T#`i&Q#`i&R#`ic#`ii#`iT#`i!b#`i~P@SO#o#OO&U!aO&b!`O&q!cO'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO'^!dO'_!dO^#`ix#`i!t#`i!u#`i&V#`i'`#`i'a#`i'b#`i'c#`i'd#`i'e#`iy#`i!T#`i&Q#`i&R#`ic#`ii#`iT#`i!b#`i~P@SO!t!eO!u!eO#o#OO&U!aO&V!eO&b!`O&q!cO'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO'^!dO'_!dO'`!eO'a!eO'b!eO^#`ix#`i'c#`i'd#`i'e#`iy#`i!T#`i&Q#`i&R#`ic#`ii#`iT#`i!b#`i~P@SO!t!eO!u!eO#o#OO&U!aO&V!eO&b!`O&q!cO'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO'^!dO'_!dO'`!eO'a!eO'b!eO'c!fO^#`ix#`i'd#`i'e#`iy#`i!T#`i&Q#`i&R#`ic#`ii#`iT#`i!b#`i~P@SO!t!eO!u!eO#o#OO&U!aO&V!eO&b!`O&q!cO'R!_O'T]O'U!_O'V!_O'W!_O'X!`O'Y!`O'Z!`O'[!aO']!bO'^!dO'_!dO'`!eO'a!eO'b!eO'c!fO'd!gO^#`ix#`i'e#`iy#`i!T#`i&Q#`i&R#`ic#`ii#`iT#`i!b#`i~P@SOP#kXR#kX^#kXx#kX!r#kX!t#kX!u#kX!w#kX#o#kX&U#kX&V#kX&q#kX'R#kX'U#kX'V#kX'W#kX'X#kX'Y#kX'Z#kX'[#kX']#kX'^#kX'_#kX'`#kX'a#kX'b#kX'c#kX'd#kX'e#kXy#kX!T#kX&Q#kX&R#kXc#kXi#kXT#kX!b#kX~P%TO^#kax#kay#ka!T#ka&Q#ka&R#kac#kai#kaT#ka!b#ka~P5rOWV'U'_'^!rf'j&c&fe&_~",
  goto: "!Bi'vPPPPPPPPPP'w'}P(dPP(g(j(rP(xPP+dPP.`PP.dP0iPPPP.d2x2x.dPPP.d5[P7dP7h8k8kP8yP.dP9}:Q:WP:W:b:W:WP:e:|;SP:sP:sP.dP;c=qP=y>wP?rPP@jP?r?rP?r?rPP?r?rPP?rPP.d@nP@nBu.d.dP.dF_GvI]JpLPM^Ni! r!!y!$O!%R!%R!%R.dP.d!%V!%V!%V.d!%Y!&t!&|!'S.d!'V.d.d!(q!*]!*c.d.dP!*sPPPPP!*w!+R!+^!+dPP!+l!+{P!,_!,q!,}!-|!.U!.w!/e!/m'w'wP!0VP!0o!1T'wP!1c!1r!1x!2P'wP!2V!2a'wP'wP'wP'wP'wPP'w'w'wP'wP'w'wP!2g!2j'w!2p!3a!3g!3m!3s!3y!4P!4V!4a!4k!4q!4w!4}!5X!5_!5e!5k!5q!5w!5}!6T!6_!6e!6o!6y!7TPPPPPPPPPPP!7a!7jPP!7rPPP!7uPPP!<z!=Q!=W!=xP!={!>O!>`P!>fPPPPPPPPP!>{!?O!AO!A[!A_PPPPPPPPPPPPPPPPPPP!Ag!Ak!AnPPPP!Aq!At!BS!BV!BY!B]!B`!Bc!BfXfOg#m%[wcOdg#m%[&r&w&{)p)r)y)|*Q*S,k._/^/u/}R#`bR&R#`Q(b&QV-a+V-b.pX(a&Q+V-b.p!d^O^gpqr!i!j!k!l!m!n!o!p!q!r!s#U#m#z$}%[&g*b+v-v.g.}/d/k0Q0R0XW(`&Q+V-b.p`)P&e)Q)T+o+t-q.y/jQ-`+U#q0TUVlmn}!R!S!^!u!y!z#W#[$g$k%Z%o'T'W'^'d'g'h(O(x({*`*c*i*k*m*v+w,x,z-T-V-o-w.f/W/]/q/r0T0U0V0W0Y0Z0[0]0^0_0`0a0b0c0d0f0r%U_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#U#W#[#m#z$g$k$}%Z%[%o&g'T'W'^'d'g'h(O(x({*`*b*c*i*k*m*v+v+w,x,z-T-V-o-v-w.f.g.}/W/]/d/k/q/r0Q0R0T0U0V0W0X0Y0Z0[0]0^0_0`0a0b0c0d0f0rQ$]{Q&`#kQ&l$QW(_&Q+V-b.pQ(f&U`)O&e)Q)T+o+t-q.y/jQ,S)cQ-_+UR-e+[T#X`#Y%V_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#U#W#[#m#z$g$k$}%Z%[%o&g'T'W'^'d'g'h(O(x({*`*b*c*i*k*m*v+v+w,x,z-T-V-o-v-w.f.g.}/W/]/d/k/q/r0Q0R0T0U0V0W0X0Y0Z0[0]0^0_0`0a0b0c0d0f0r%U_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#U#W#[#m#z$g$k$}%Z%[%o&g'T'W'^'d'g'h(O(x({*`*b*c*i*k*m*v+v+w,x,z-T-V-o-v-w.f.g.}/W/]/d/k/q/r0Q0R0T0U0V0W0X0Y0Z0[0]0^0_0`0a0b0c0d0f0ra)O&e)Q)T+o+t-q.y/j%U_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#U#W#[#m#z$g$k$}%Z%[%o&g'T'W'^'d'g'h(O(x({*`*b*c*i*k*m*v+v+w,x,z-T-V-o-v-w.f.g.}/W/]/d/k/q/r0Q0R0T0U0V0W0X0Y0Z0[0]0^0_0`0a0b0c0d0f0rQ%T!ta(}&e)Q)T+o+t-q.y/j%U_OUV^glmnpqr}!R!S!^!i!j!k!l!m!n!o!p!q!r!s!u!y!z#U#W#[#m#z$g$k$}%Z%[%o&g'T'W'^'d'g'h(O(x({*`*b*c*i*k*m*v+v+w,x,z-T-V-o-v-w.f.g.}/W/]/d/k/q/r0Q0R0T0U0V0W0X0Y0Z0[0]0^0_0`0a0b0c0d0f0rR+n(|T#sl}W#QX%u(V+Ph$`|!O#l#t$_$d'X'b*X*a,v.bQ%x#TS']$g'^`)R&e)Q)T+o+t-q.y/jW)g&n,Y.V/XQ+|)XR,^)ki$`|!O#l#t$_$d'X'b*X*a,v.bQ#neQ$UuS%z#U0QQ&d#uQ'Q$]Q'V$bQ(w&`S)Z&g0RQ+n(|Q,y*^^-O*b+v-v.g.}/d/kQ.e,{Q/a.dR/w/bR&f#wQ)V&eR+x)Ta)R&e)Q)T+o+t-q.y/jR+p(}WfOg#m%[S%z#U0QS)Z&g0R_-O*b+v-v.g.}/d/kX!^W,}0O0PWfOg#m%[_-O*b+v-v.g.}/d/k!dYO^gpqr!i!j!k!l!m!n!o!p!q!r!s#U#m#z$}%[&g*b+v-v.g.}/d/k0Q0R0XS#xo0t#p0SUVlmn}!R!S!^!u!y!z#W#[$g$k%Z%o'T'W'^'d'g'h(O(x({*`*c*i*k*m*v+w,x,z-T-V-o-w.f/W/]/q/r0T0U0V0W0Y0Z0[0]0^0_0`0a0b0c0d0f0rR0e!ZQ#RXV(U%u(V+P!j%_!w#O%b%c%d%i%t&s'O'U'n'p'w'z(X(u(y)l*s*z*|+j,T,X,`,c,h-Y.X.Z.[.k.m/T/e/gQ'{%jR*p'm!j%a!w#O%b%c%d%i%t&s'O'U'n'p'w'z(X(u(y)l*s*z*|+j,T,X,`,c,h-Y.X.Z.[.k.m/T/e/gR'|%j!k%e!w#O%b%c%d%i%t&s'O'U'n'p'w'z(X(u(y)l*s*z*|+j,T,X,`,c,h-Y.X.Z.[.k.m/T/e/gT'o%_%a!d^O^gpqr!i!j!k!l!m!n!o!p!q!r!s#U#m#z$}%[&g*b+v-v.g.}/d/k0Q0R0X#q0TUVlmn}!R!S!^!u!y!z#W#[$g$k%Z%o'T'W'^'d'g'h(O(x({*`*c*i*k*m*v+w,x,z-T-V-o-w.f/W/]/q/r0T0U0V0W0Y0Z0[0]0^0_0`0a0b0c0d0f0r!d^O^gpqr!i!j!k!l!m!n!o!p!q!r!s#U#m#z$}%[&g*b+v-v.g.}/d/k0Q0R0Xn!lW$t$u$v$w$x$y${%y'f)Y,}0O0P0g#p0TUVlmn}!R!S!^!u!y!z#W#[$g$k%Z%o'T'W'^'d'g'h(O(x({*`*c*i*k*m*v+w,x,z-T-V-o-w.f/W/]/q/r0T0U0V0W0Y0Z0[0]0^0_0`0a0b0c0d0f0r!{0]!X#r#v#w$e$f$o%U%k%l%{&O'['c'k*[*^*j+O+k+m,{-S-U-X-y.c.d.h.v.|/b/p/s/{/|0k0l0m0n0o0p0q0st!iW$q$r$s$t$u$v$w$x$y${%y'f)Y,}0O0P0g#R0Y!X#r#v#w$e$f$o%U%k%l%{&O'['c'k*[*^*j+O+k+m,{-S-U-X-y.c.d.h.v.|/b/p/s/{/|0h0i0j0k0l0m0n0o0p0q0sr!jW$r$s$t$u$v$w$x$y${%y'f)Y,}0O0P0g#P0Z!X#r#v#w$e$f$o%U%k%l%{&O'['c'k*[*^*j+O+k+m,{-S-U-X-y.c.d.h.v.|/b/p/s/{/|0i0j0k0l0m0n0o0p0q0sp!kW$s$t$u$v$w$x$y${%y'f)Y,}0O0P0g!}0[!X#r#v#w$e$f$o%U%k%l%{&O'['c'k*[*^*j+O+k+m,{-S-U-X-y.c.d.h.v.|/b/p/s/{/|0j0k0l0m0n0o0p0q0sl!mW$u$v$w$x$y${%y'f)Y,}0O0P0g!y0^!X#r#v#w$e$f$o%U%k%l%{&O'['c'k*[*^*j+O+k+m,{-S-U-X-y.c.d.h.v.|/b/p/s/{/|0l0m0n0o0p0q0sj!nW$v$w$x$y${%y'f)Y,}0O0P0g!w0_!X#r#v#w$e$f$o%U%k%l%{&O'['c'k*[*^*j+O+k+m,{-S-U-X-y.c.d.h.v.|/b/p/s/{/|0m0n0o0p0q0sh!oW$w$x$y${%y'f)Y,}0O0P0g!u0`!X#r#v#w$e$f$o%U%k%l%{&O'['c'k*[*^*j+O+k+m,{-S-U-X-y.c.d.h.v.|/b/p/s/{/|0n0o0p0q0sf!pW$x$y${%y'f)Y,}0O0P0g!s0a!X#r#v#w$e$f$o%U%k%l%{&O'['c'k*[*^*j+O+k+m,{-S-U-X-y.c.d.h.v.|/b/p/s/{/|0o0p0q0sd!qW$y${%y'f)Y,}0O0P0g!q0b!X#r#v#w$e$f$o%U%k%l%{&O'['c'k*[*^*j+O+k+m,{-S-U-X-y.c.d.h.v.|/b/p/s/{/|0p0q0sb!rW${%y'f)Y,}0O0P0g!o0c!X#r#v#w$e$f$o%U%k%l%{&O'['c'k*[*^*j+O+k+m,{-S-U-X-y.c.d.h.v.|/b/p/s/{/|0q0s`!sW%y'f)Y,}0O0P0g!m0d!X#r#v#w$e$f$o%U%k%l%{&O'['c'k*[*^*j+O+k+m,{-S-U-X-y.c.d.h.v.|/b/p/s/{/|0sT$z!s0dR%T!t$R!vW!X#V#r#v#w#y#{$e$f$o$p$q$r$s$t$u$v$w$x$y${%U%k%l%y%{&O&h'['c'f'k)Y*[*^*j+O+k+m,{,}-S-U-X-y.c.d.h.v.|/b/p/s/{/|0O0P0g0h0i0j0k0l0m0n0o0p0q0sQ%X!uV*l'h*m-VX%W!u'h*m-VR%]!v$R!xW!X#V#r#v#w#y#{$e$f$o$p$q$r$s$t$u$v$w$x$y${%U%k%l%y%{&O&h'['c'f'k)Y*[*^*j+O+k+m,{,}-S-U-X-y.c.d.h.v.|/b/p/s/{/|0O0P0g0h0i0j0k0l0m0n0o0p0q0s$R!{W!X#V#r#v#w#y#{$e$f$o$p$q$r$s$t$u$v$w$x$y${%U%k%l%y%{&O&h'['c'f'k)Y*[*^*j+O+k+m,{,}-S-U-X-y.c.d.h.v.|/b/p/s/{/|0O0P0g0h0i0j0k0l0m0n0o0p0q0sQ%q!zR(P%oS%n!z%o[)q&r)r,k/^/u/}T,b)p._T#]a#^Q$OsS&S#b$PR(e&TW#}s#b$P&TV)[&i)_,RQ)^&iR,Q)_Q,O)]V/P-{/Q/mQ)b&kQ+Y(dQ-d+ZQ/S.OR/h.qWfOg#m%[Q)t&rQ*O&wQ,d)rR,m)|Q$TtQ&V#cQ&q$VQ(i&WQ(k&YR+`(jQ$TtQ&V#cQ(i&WR+`(jQ&p$TQ&v$XQ&z$YQ&}$ZQ'P$[Q(h&VQ(o&[Q(r&]Q(t&^Q(v&_Q)o&qQ+_(iQ+b(kQ+e(lR-h+`Q)e&mV.Q,U.R/VQ$XwQ$YxQ$ZyQ$[zQ&[#gQ&]#hQ&^#iQ&_#jQ(l&ZX)d&m,U.R/VQ&o$TS(g&V&pQ)n&qS+^(h(iS+a(k)oS-g+_+`Q-j+bR.s-hQ)h&nV.U,Y.V/XQ)m&oQ+](gQ,a)nQ-f+^Q-i+aQ.r-gQ.t-jR/i.sQ&u$XQ&y$YS(n&[&vS(q&]&zS+d(l(oQ+g(rR-l+eQ&t$XU(m&[&u&vU+c(l(n(oS-k+d+eR.u-lQ)t&rQ,d)rQ.`,kV/t/^/u/}Q&x$YU(p&]&y&zS+f(q(rR-m+gQ*O&wR,m)|S){&w)|R,j)yQ,l){R.^,jQ&|$ZS(s&^&}R+h(tQ*U&{R,q*SR$h!TQ'`$gR*d'^WdOg#m%[Y#ad)p)y*Q._S)p&r)rS)y&w)|S*Q&{*SX._,k/^/u/}Q#Y`R%|#YQ!VQR$i!VQ$l!XR'e$lQ*Y'RR,w*YQ-r+rR.z-rQ+u)SR-u+uQ)U&eS+y)U+zR+z)VQ'q%`S*t'q,iR,i)xQ-Z*yR.l-ZQ%v#RR(W%vQ'i%XR*n'iQ%p!zS(Q%p(RR(R%qQ#^aR&P#^Q+W(bR-c+WQ&j#}R)`&jQ-|,OR/R-|Q/U.PR/o/UQ,V)eR.S,VQ,Z)hR.W,ZQ)s&rS,e)s,fR,f)tQ/_.`R/v/_Q)}&wS,n)},oR,o*OQ*T&{S,r*T,sR,s*UQ'_$gS*e'_*fR*f'`UhO#m%[S#ph#qR#qiQjOQ&b#mR'l%[UiO#m%[R#ogR(c&QWWOg#m%[S!XUVS#V^0TS#rl}Q#vmQ#wnW#ypq0U0VS#{r0WQ$e!RQ$f!SQ$o!^S$p!i0YQ$q!jQ$r!kQ$s!lQ$t!mQ$u!nQ$v!oQ$w!pQ$x!qQ$y!rQ${!sW%U!u'h*m-VQ%k!yS%l!z%oQ%y#UQ%{#WQ&O#[S&h#z0fS'[$g'^U'c$k'd*iQ'f$}Q'k%ZQ)Y&gQ*['TQ*^'WQ*j'gQ+O(OQ+k(xQ+m({Q,{*`^,}*b+v-v.g.}/d/kQ-S*cQ-U*kQ-X*vQ-y+wQ.c,xQ.d,zQ.h-TQ.v-oQ.|-wQ/b.fQ/p/WQ/s/]Q/{/qQ/|/rQ0O0QQ0P0RQ0g0XQ0h0ZQ0i0[Q0j0]Q0k0^Q0l0_Q0m0`Q0n0aQ0o0bQ0p0cQ0q0dR0s0rQ!YUR![VQ#ulR$b}Q$a|Q$c!OQ&a#lQ&c#tQ'R$_Q'Y$dQ*_'XQ*h'bU,u*X,v.bR,|*aR'S$_R)W&eS)S&e)TS+r)Q+oQ-t+tV.x-q.y/jQ+s)QR-p+oQ-P*bQ-x+vQ.{-vQ/c.gQ/l.}Q/x/dR/z/kR#SXW%`!w%c'n*|Q%s#OQ's%bQ'u%dQ'y%iQ(T%tQ)x&sQ*W'OQ*]'UU*r'p*s,hW*x'w-Y.k/eQ*}'zQ+Q(XQ+i(uQ+l(yQ,_)lQ-[*zQ-n+jQ.P,TQ.T,XQ.Y,`Q.],cQ/Y.XQ/Z.ZQ/[.[Q/f.mQ/n/TR/y/gQ%f!wQ't%cQ*q'nR-^*|R*{'wQ*y'wV.j-Y.k/eT$|!s0dR%Y!uR%r!zR,P)]`eOg#m%[&r&w)r)|T*R&{*SR)f&mR)i&nR)u&rR*P&wR.a,kR*V&{R'a$g",
  nodeNames: "\u26A0 { { < ( FormatSpec None LineComment DocComment Program ImportDeclaration Attribute @ AttributeName ) ( AttributeArgs AttributeArg ArgumentName : ArithOp Integer Float String Escape } Interpolation { Char CString Escape Boolean true false null self VariableName TypeName ConstName ParenthesizedExpression , ] [ ListExpression IfExpression if LetCondition const VariableDefinition ConstDefinition TupleBinding { Block else MatchExpression match MatchBody MatchArm BindingPattern mut VariantPattern PatternArgs LiteralPattern TuplePattern => AssignStatement AssignOp ReturnStatement return BreakStatement break ContinueStatement continue ClosureExpression async ClosureParams ClosureParam own TypeName QualifiedType . GenericType > < TypeArgs ? OptionalType ArrayType ; TupleType FunctionType fn extern PointerType HandleType shared weak AnyType any void UnaryExpression LogicOp ! BitOp BitOp HandleExpression AwaitExpression await BinaryExpression ArithOp ArithOp BitOp BitOp BitOp RangeOp CompareOp LogicOp LogicOp LogicOp ReturnStatement BreakStatement ContinueStatement CastExpression as MemberExpression PropertyName TupleIndex DerefOp CallExpression ArgList Argument ArgumentName Block GenericExpression TypeArgs IndexExpression StructLiteral StructLiteralBody Entry FieldName TryExpression UnwrapExpression Escape Interpolation { pub export import pkg ImportPath Namespace ImportList ImportName c link ImportAlias FunctionDeclaration unsafe FunctionName ConstructorName TypeParams TypeParam TypeDefinition ParamList Param ReturnType ExternDeclaration StructDeclaration struct Implements implements StructBody FieldDeclaration EnumDeclaration enum EnumBody Variant VariantName VariantFields InterfaceDeclaration interface InterfaceBody FunctionSignature TypeAlias type TestDeclaration test VariableDeclaration var WhileStatement while ForStatement for in BreakStatement ContinueStatement AssertStatement assert DeferStatement defer UnsafeBlock SelectStatement select SelectBody SelectArm ExpressionStatement",
  maxTerm: 313,
  context: trackContext,
  nodeProps: [
    ["openedBy", 14, "(", 25, "{", 41, "[", 82, "<"],
    ["closedBy", 15, ")", 42, "]", 51, "}", 83, ">"]
  ],
  skippedNodes: [0, 7, 8],
  repeatNodeCount: 26,
  tokenData: "3a~RvXY#iYZ#w]^#ipq#iqr#|rs$Zuv$nvw${wx%bxy'kyz'pz{'u{|([|}(q}!O(v!O!P)]!P!Q)r!Q!R+s!R![-n![!]/O!]!^/T!^!_/Y!_!`/w!`!a0^!a!b0c!b!c0p!c!}0u!}#O1W#P#Q1]#Q#R1b#R#S1o#T#V1o#V#W2Q#W#o1o#o#p2k#p#q2p#q#r3V#r#s3[~#nR&Z~XY#i]^#ipq#i~#|O&[~~$RP#Y~!_!`$U~$ZO'a~~$`P&c~rs$c~$fPrs$i~$nO'j~~$sP'V~!_!`$v~${O&w~~%QQ'T~vw%W!_!`%]~%]O'c~~%bO&x~~%eVOY%zZw%zx#O%z#O#P&V#P;'S%z;'S;=`'e<%lO%z~%}Pwx&Q~&VOl~~&YUOY%zZ#i%z#i#j&l#j;'S%z;'S;=`'e<%lO%z~&oQwx&Q#o#p&u~&xVOY&uZw&ux#q&u#q#r%z#r;'S&u;'S;=`'_<%lO&u~'bP;=`<%l&u~'hP;=`<%l%z~'pO_~~'uO^~~'zQ'R~uv(Q!_!`(V~(VO'W~~([O&u~~(aQ'X~uv(g!_!`(l~(lO'Y~~(qO&s~~(vOx~~({Q&b~uv)R!_!`)W~)WO'Z~~)]O&t~~)bP!r~!O!P)e~)jP'^~!_!`)m~)rO'_~~)wQ'U~!P!Q)}!_!`+n~*SWV~OY*lZq*lqr+Tr!P*l!P!Q+T!Q;'S*l;'S;=`*}<%lO*l~*qSV~OY*lZ;'S*l;'S;=`*}<%lO*l~+QP;=`<%l*l~+[SW~V~OY+TZ;'S+T;'S;=`+h<%lO+T~+kP;=`<%l+T~+sO&v~~+xZe~!O!P,k!Q![-n!d!e.S!g!h-S!q!r.b!z!{.m#R#S-n#U#V.S#X#Y-S#c#d.b#l#m.m~,nP!Q![,q~,vSf~!Q![,q!g!h-S#R#S,q#X#Y-S~-VR{|-`}!O-`!Q![-f~-cP!Q![-f~-kPf~!Q![-f~-sTe~!O!P,k!Q![-n!g!h-S#R#S-n#X#Y-S~.XRe~!Q!R.S!R!S.S#R#S.S~.gQe~!Q!Y.b#R#S.b~.rSe~!Q![.m!c!i.m#R#S.m#T#Z.m~/TOc~~/YO!z~~/_Q!u~!^!_/e!_!`/r~/jP'[~!_!`/m~/rO&{~~/wO'b~~/|Q&m~!_!`0S!`!a0X~0XO'`~~0^O!b~~0cO!t~~0hP!w~!a!b0k~0pO'e~~0uO[~~0zS&`~!Q![0u!c!}0u#R#S0u#T#o0u~1]Oz~~1bOy~~1gP']~!_!`1j~1oO&z~~1tS&_~!Q![1o!c!}1o#R#S1o#T#o1o~2VT&_~rs2f!Q![1o!c!}1o#R#S1o#T#o1o~2kO&f~~2pO!T~~2uQ&q~!_!`2{#p#q3Q~3QO&y~~3VO'd~~3[Oi~~3aO'S~",
  tokenizers: [uniTokens, 3, new import_lr2.LocalTokenGroup("#P~RRrs[#O#Pa#o#p!y~aO'i~~dUOYvZ#iv#i#j{#j;'Sv;'S;=`!s<%lOv~{Oh~~!QPh~#o#p!T~!WVOY!TZr!Ts#q!T#q#rv#r;'S!T;'S;=`!m<%lO!T~!pP;=`<%l!T~!vP;=`<%lv~#OOk~~", 92, 250), new import_lr2.LocalTokenGroup("#]~RRrs[#O#Pm#o#p#V~_Prsb~ePrsh~mO'l~~pUOY!SZ#i!S#i#j!X#j;'S!S;'S;=`#P<%lO!S~!XO$S~~!^P$S~#o#p!a~!dVOY!aZr!as#q!a#q#r!S#r;'S!a;'S;=`!y<%lO!a~!|P;=`<%l!a~#SP;=`<%l!S~#[O$U~~", 104, 303), new import_lr2.LocalTokenGroup("y~RQrsX#O#P^~^O&h~~aSOYmZ;'Sm;'S;=`r<%lOm~rOn~~uP;=`<%lm~", 40, 253)],
  topRules: { "Program": [0, 9] },
  specialized: [{ term: 246, get: (value, stack) => specializeCap(value, stack) << 1, external: specializeCap }, { term: 245, get: (value) => spec_identifier[value] || -1 }],
  tokenPrec: 10178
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
