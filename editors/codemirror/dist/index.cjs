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
var newline = 217;
var fieldName = 218;
var memberKw = 219;
var structBrace = 1;
var blockBrace = 2;
var genericOpen = 3;
var closureOpen = 4;
var FormatSpec = 5;
var shiftRight = 220;
var greaterEqual = 221;
var shiftRightAssign = 222;
var constIdent = 223;
var noneKw = 6;
var braceR = 16;
var braceL = 17;
var InterpolationStart = 26;
var parenR = 40;
var parenL = 41;
var bracketR = 43;
var bracketL = 44;
var _if = 47;
var match = 56;
var _while = 175;
var _for = 177;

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
      case newline:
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
var spec_identifier = { __proto__: null, import: 22, pkg: 25, as: 40, c: 45, true: 66, false: 68, null: 70, self: 72, if: 94, const: 98, else: 108, match: 112, mut: 120, async: 136, fn: 168, shared: 174, weak: 176, any: 180, void: 182, await: 198, link: 267, pub: 278, export: 280, unsafe: 282, own: 296, extern: 302, struct: 306, implements: 310, enum: 318, interface: 330, type: 338, test: 342, var: 346, while: 350, for: 354, in: 356, return: 360, break: 364, continue: 368, assert: 372, defer: 376 };
var parser = import_lr2.LRParser.deserialize({
  version: 14,
  states: "!GhO$kQROOO$rOpO'#CzOOQP'#DR'#DROOQP'#DS'#DSOOQP'#DT'#DTO&tQRO'#DWO&{QRO'#DZOOQP'#Dn'#DnO'SQQO'#DsO'[QQO'#DqOOQP'#E]'#E]OOQP'#E_'#E_OOQP'#E`'#E`O'aQRO'#E[O+^QTO'#GdOOQP'#H`'#H`O,^OWO'#CsO,lO`O'#CsO,zQRO'#FYOOQO'#Gs'#GsO-kQQO'#I[O.UQQO'#FXOOQP'#HY'#HYO1cQRO'#G{O1pQRO'#HXO1pQRO'#HXQOQQOOOOQP'#C|'#C|O1{QRO'#D[O$}QRO'#DeO2SQRO'#DqO2[QRO'#EaO'aQRO'#EaO'aQRO'#EbO2cQQO'#CfO2nQRO'#I[O2vQQO'#GaO3RQQO'#FhO3WQQO'#FjO3WQQO'#FpO3WQQO'#FvO3WQQO'#FzO3fQQO'#F|O3nQQO'#GOO1{QRO'#GQO3|QQO'#GSO4_QRO'#GVOOQP'#GX'#GXOOQP'#GZ'#GZO$}QRO'#G]O$}QRO'#G_OOOO'#Gh'#GhO4lOpO,59fOOQP,59f,59fO6}QRO'#HdO7[QQO,59rO7aQRO'#DqO7fQQO,59uOOQO'#D`'#D`O7kQQO'#DtO7vQQO'#HnO8OQQO,5:_O8TQRO,5:]O:kQTO,5:vOOQP'#Ee'#EeOOQP'#Ef'#EfOOQP'#Eg'#EgOOQP'#Eh'#EhOOQP'#Ei'#EiOOQP'#Ej'#EjOOQP'#Ek'#EkOOQP'#El'#ElOOQP'#Em'#EmOOQP'#En'#EnO'aQRO,5;OO'aQRO,5;OO'aQRO,5;OO'aQRO,5;OO'aQRO,5;OO'aQRO,5;OO'aQRO,5;OO'aQRO,5;OO'aQRO,5;OO'aQRO,5;OO'aQRO,5;OO;bQRO,5;[O;yQRO'#EuO>jQTO,5;`O?aQQO'#EzOOQP,5;e,5;eO$}QRO,5;gO@[QRO'#E}OOQP,5;h,5;hOOQP,5;l,5;lOOQP,5;m,5;mOOQP'#Gc'#GcO$}QRO,5<|O@lQQO,5;ZO$}QRO'#CuOOOO'#Gg'#GgOAdOWO,59_OOQP,59_,59_O$}QRO'#FTOOOO'#Gr'#GrOArO`O,59_OOQO'#F['#F[OOQO,5;t,5;tOOQO-E:q-E:qO2nQRO,5>vOBQQQO,5>vOBVQQO,5>vOB_QQO,5<SO3WQQO,5<UO3WQQO,5<[O3WQQO,5<bO3WQQO,5<fO3nQQO,5<jOBdQRO'#DcOOQP,5;s,5;sOOQP,5=g,5=gOOQP-E:y-E:yOBkQRO,5=sOBvQRO'#HeOOQO'#He'#HeO3nQQO'#D^O.UQQO,59vOB}QRO,5:POCUQQO,5:]OEjQTO,5:{O'aQRO,5:{OHpQTO,5:|OOQP'#Cj'#CjOIgQRO'#CiOIxQRO,59QO2iQQO,59QO3fQQO,59QOOQO'#F`'#F`OJWQQO,5>vOOQP,5<{,5<{O2nQRO,5<SOOQO'#Fc'#FcOJ`QQO,5<UOJkQQO,5<[OJvQQO,5<bOKOQSO,5<fO.UQQO,5<hOOQO'#Da'#DaOKWQQO'#DbOOQO'#Hf'#HfOKiQSO,5<jO.UQQO,5<lOKqQQO,5<nO3nQQO,5<nOKyQRO,5<qOLWQRO,5<wOLeQRO,5<yOOOO-E:f-E:fOOQP1G/Q1G/QOLrQRO,5>OOL|QQO,5>OOMXQRO,5;`OOQP1G/^1G/^OMrQRO,5:vON]QRO,5:{ONvQRO,5:|OOQP1G/a1G/aO! aQQO,5:`O!!XQQO,5>YO!!aQQO,5>YOOQO1G/y1G/yO!!iQTO1G/wOOQP1G/w1G/wO!&_QTO1G0jO!&oQTO1G0jO!){QTO1G0jO!*VQTO1G0jO!-`QTO1G0jO!-gQTO1G0jO!0jQTO1G0jO!0tQTO1G0jO!3}QTO1G0jO!4UQTO1G0jO!6iQTO1G0jOOQP'#Eq'#EqOOQP'#Er'#ErOOQP'#Es'#EsOOQP1G0v1G0vO!7cQRO'#EvOOQO'#Ew'#EwO!7mQQO'#EvO!7rQQO'#IUO!7zQQO,5;aO$}QRO'#EvOBdQRO'#ExOOQP1G0z1G0zOOQP'#Dv'#DvO!:uQRO'#HoO!:|QQO'#HpO!;[QRO'#HoO! aQQO'#EOO!;cQQO'#EQO! aQQO'#ETOOQP'#Ho'#HoO!;jQQO,5;fO!;oQQO'#ERO!;tQQO'#EUO!;{QQO'#EXO!<ZQRO1G1RO!<bQRO'#FOOOQO'#FP'#FPO!<rQQO'#FOO!<wQRO'#GqO!=XQRO'#IVO!=XQRO'#IVO!=dQQO,5;iO!=iQRO1G2hO!@{QTO'#HoO!ASQTO'#HoO!CjQTO1G0uO!DaQRO,59aOOOO-E:e-E:eOOQP1G.y1G.yO!DkQRO,5;oOOOO-E:p-E:pOJWQQO1G4bO2nQRO1G4bO!DuQQO1G4bO2nQRO1G1nOJ`QQO1G1pOJkQQO1G1vOJvQQO1G1|O!DzQSO1G2QO!ESQSO1G2UO!E[QQO,59}O!EaQSO,59xO!GuQTO1G/bO!IpQRO'#DgOOQP1G/k1G/kO8TQRO1G/wO!L^QTO1G0gO!MTQQO,59TO!M]QRO,59TO!MnQQO1G.lO!MyQRO1G.lO!NXQRO1G.lO!NjQQO'#FaO!N{QQO'#FdO# ^QRO1G4bO# oQQO1G4bOJWQQO1G1nO#!]QRO'#FnO! aQQO'#FlOOQP1G1p1G1pO#!jQQO1G1pO#!oQQO1G1pO##fQRO'#FrOOQP1G1v1G1vO##sQQO1G1vO##xQQO1G1vO#$fQRO'#FxOOQP1G1|1G1|O#$sQQO1G1|O! aQQO1G2QO!D}QSO1G2QOOQP1G2S1G2SO#$xQQO'#HgO#%QQQO,59|O$}QRO1G2UO@lQQO1G2UOOQP1G2W1G2WO$}QRO1G2YO3nQQO1G2YO#%VQQO1G2YO#%_QRO,5=TO#%lQRO1G3jOOQO-E:g-E:gO#(`QRO1G0jO#(pQRO1G0jO#+pQRO1G0jO#+zQRO1G0jO#.wQRO1G0jO#/OQRO1G0jO#1uQRO1G0jO#2PQRO1G0jO#4|QRO1G0jO#5TQRO1G0jO#5[QRO1G0jO#5xQRO1G0uO#6cQRO1G/wO#7VQRO1G/bO#7sQRO1G0gO#8^QQO1G/zOOQO,5=Z,5=ZO#8iQQO1G3tOOQO-E:m-E:mO#8qQRO,5;bO#8xQRO,5>pO#9VQQO,5>pOOQP1G0{1G0{O#9_QRO,5;bO#9iQQO,5;dO!;{QQO,5:cO?aQQO'#D{OOQP,5:d,5:dO#9nQQO,5>[O#9xQQO,5>[OOQP,5:i,5:iO#:TQQO,5:jO#:`QQO,5:lO#<zQRO,5:oOOQP1G1Q1G1QO!;cQQO,5:mO#?wQRO,5:pO! aQQO,5:pO#BtQRO,5:sOOQP,5:s,5:sOOQP7+&m7+&mO$}QRO,5;jOOQP,5=],5=]OOQP-E:o-E:oO#C[QRO,5>qOOQP1G1T1G1TO#CgQTO,5:oO#D^QTO,5:pO#ETQTO,5:sOOOO1G.{1G.{O#EzQQO1G.{OOOO1G1Z1G1ZO#FPQQO1G1ZO#FUQRO7+)|O# oQQO7+)|OJWQQO7+)|O2nQRO7+)|OJWQQO7+'YOOQP7+'[7+'[O#!jQQO7+'[O#!oQQO7+'[OOQP7+'b7+'bO##sQQO7+'bO##xQQO7+'bOOQP7+'h7+'hO#$sQQO7+'hO! aQQO7+'lO#FgQSO7+'lO$}QRO7+'pO@lQQO7+'pOOQP1G/i1G/iO$}QRO1G/dO#FlQQO7+$|O#FtQQO'#DkOOQO'#Dm'#DmO#GYQQO'#DmO#GbQQO'#DoOOQO'#Hj'#HjO#GiQQO'#DhO#GtQRO'#GmO#HRQRO'#HiO#HRQRO'#HiO#H^QQO,5:RO#HcQQO'#DiO#HhQTO7+%cOOQP7+%c7+%cOOQP,5=P,5=PO#IhQQO'#CnOOQP1G.o1G.oO!MTQQO1G.oOOQP-E:c-E:cOOQP'#FW'#FWOOQP7+$W7+$WO!MnQQO7+$WO3fQQO7+$WO#IvQQO'#FbO#JRQQO'#I]O#JZQQO,5;{O#J`QQO'#FeO#JeQQO'#I^O#JmQQO,5<OOOQO'#Fe'#FeO#JrQQO'#FeO#JzQQO'#FgOOQP7+)|7+)|O#KRQRO7+'YO# oQQO7+'YO-VQQO'#I[O#KaQQO'#FoO#KfQRO'#GwO#KsQRO'#I_O#KsQRO'#I_O#LOQQO,5<YO2VQQO'#I[O2yQQO'#I[O#LTQQO,5<WOOQP'#Ft'#FtO#L`QRO'#FsO#LnQRO'#GyO#L{QRO'#I`O#L{QRO'#I`O#MWQQO,5<^OOQP'#Fy'#FyO#M]QRO'#GzO#MjQRO'#IbO#MjQRO'#IbO#MuQQO,5<dO#MzQRO7+'lO#NYQQO,5>RO#NkQQO,5>ROOQO1G/h1G/hO#NsQRO7+'pO$ QQSO7+'pO$ YQRO7+'tO$ aQQO7+'tO$}QRO7+'tO3nQQO7+'tP$}QRO'#GiO$ fQRO7+%cP#HcQQO'#GoO$!YQRO1G0|O$}QRO1G0|OOQO,5=[,5=[O$!dQRO1G4[OOQO-E:n-E:nOOQP1G1O1G1OOOQP1G/}1G/}O$!qQQO,5:gO$!vQQO,5=YO$#XQQO1G3vOOQO-E:l-E:lOOQP1G0U1G0UO$}QRO1G0UOOQP1G0W1G0WO$#cQQO1G0XO$%}QRO1G0[O$&eQRO1G1UO$&rQTO1G0[OOOO7+$g7+$gOOOO7+&u7+&uOOQP<<Mh<<MhO$'iQRO<<MhO# oQQO<<MhOJWQQO<<MhO$'zQRO<<JtO# oQQO<<JtOOQP<<Jv<<JvO#!jQQO<<JvOOQP<<J|<<J|O##sQQO<<J|OOQP<<KS<<KSO$(YQRO<<KWO! aQQO<<KWO$(hQRO<<K[O$(uQSO<<K[O$(}QRO7+%OOOQP<<Hh<<HhO#GbQQO'#DlOOQO,5:V,5:VOOQO,5:X,5:XO$)UQQO'#HkO$)^QQO,5:ZO!HoQQO'#GlO$)cQQO,5:SO$)nQRO,5:SO$}QRO,5:SOOQP,5=X,5=XOOQP-E:k-E:kO$)uQRO,5>TOOQP1G/m1G/mOOQO,5:T,5:TO$*QQQO'#CoO$*]QQO'#H[O$*eQQO,59YOOQP7+$Z7+$ZP2iQQO'#GeOOQP<<Gr<<GrO$*jQRO<<GrO! aQQO,5;|O$*xQQO,5>wO$+ZQQO,5>wOOQO1G1g1G1gO@lQQO,5<PO$+cQQO,5>xO$+tQQO,5>xOOQP1G1j1G1jOOQO,5<P,5<PO$+|QQO,5<PO$,RQRO,5<RO$,gQQO,5<ROOQP<<Jt<<JtO@lQQO,5<ZOOQP,5=c,5=cOOQP-E:u-E:uO$,nQRO,5>yOOQP1G1t1G1tO! aQQO'#GnO$,yQQO1G1rO$-RQRO'#FuOOQP,5<_,5<_OOQP,5=e,5=eOOQP-E:w-E:wO$-ZQRO,5>zOOQP1G1x1G1xOOQP,5=f,5=fOOQP-E:x-E:xO$-fQRO,5>|OOQP1G2O1G2OOOQO,5=U,5=UO$-qQQO1G3mOOQO-E:h-E:hO$}QRO<<K[OOQP<<K`<<K`O$}QRO<<K`O$ YQRO<<K`O$.SQQO<<K`O$.XQRO7+&hP$.cQRO'#GpOOQP1G0R1G0RO$.mQRO7+%pO$1ZQRO7+%sO$1qQTO7+%sOOQPANCSANCSO$2kQROANCSO# oQQOANCSOOQPAN@`AN@`O$2|QROAN@`OOQPAN@bAN@bOOQPAN@hAN@hO$3[QROAN@rO$}QROAN@vO$3jQQO,5:WO$3oQQO,5>VO$3vQQO,5>VOOQO1G/u1G/uOOQO,5=W,5=WOOQO-E:j-E:jO$)nQRO1G/nO$}QRO1G/nO$4OQRO1G/nOOQP1G/n1G/nO$4]QRO1G/nO$4dQQO,59ZO$4oQQO,5=vO$4}QQO,5=vOOQP1G.t1G.tO!MnQQOAN=^O$5VQQO1G1hOOQO,5=a,5=aO$5eQQO1G4cOOQO-E:s-E:sO$5vQSO1G1kOOQO,5=b,5=bO$6UQQO1G4dOOQO-E:t-E:tO@lQQO1G1kO$6gQRO1G1mO! aQQO1G1mO$6{QTO1G1uO$7aQQO'#IaO$7iQQO,5<aP3nQQO'#GjO$7nQROAN@vO$ YQROAN@zOOQPAN@zAN@zO$}QROAN@zOOQP<<I[<<I[O! aQQO<<I_OOQPG28nG28nO$7{QROG28nOOQPG25zG25zO$8^QROG26bOOQO1G/r1G/rOOQO,5=V,5=VO$8kQQO1G3qOOQO-E:i-E:iO$8rQRO7+%YOOQP7+%Y7+%YO$9PQRO7+%YO$)nQRO7+%YOOQO1G.u1G.uOOQO,5=Q,5=QO$9WQQO1G3bOOQO-E:d-E:dOOQPG22xG22xO! aQQO'#GtO$9fQQO7+'SP3WQQO'#GuO$}QRO7+'VP$9qQQO'#GvO$:PQSO7+'VO$:_QRO7+'XO$}QRO7+'aO$:sQRO,5>{O$:{QQO,5>{OOQP1G1{1G1{OOQPG26fG26fO$ YQROG26fO$=jQROAN>yO$>QQTOAN>yOOQPLD.YLD.YP!HoQQO'#GkO$)nQRO<<HtO$>wQRO<<HtOOQP<<Ht<<HtP$?UQQO'#GfO$?aQQO,5=`OOQO-E:r-E:rO$?oQRO<<JqO$}QRO<<JqO$?yQRO<<J{OOQO,5=d,5=dO$@ZQRO1G4gOOQO-E:v-E:vOOQPLD,QLD,QO$@cQROAN>`OOQPAN>`AN>`O$@pQROAN@]P#!WQRO'#GxO$}QRO'#E[O$@zQRO'#EaO$}QRO'#EaO$}QRO'#EbO$)nQRO,5:]O$}QRO,5;OO$}QRO,5;OO$}QRO,5;OO$}QRO,5;OO$}QRO,5;OO$}QRO,5;OO$}QRO,5;OO$}QRO,5;OO$}QRO,5;OO$}QRO,5;OO$}QRO,5;OO! aQQO,5;ZO.UQQO,59vO$}QRO,5:{O@lQQO'#ETO$ARQQO'#EUO!;{QQO'#EXO$)nQRO1G/wO@lQQO,5:pO$AYQQO1G0XO@lQQO<<I_O$A_QQO'#DqO1{QRO'#D[O$AdQQO,5:]O!;cQQO,5:mO$AiQQO7+$|O7aQRO'#DqO$AqQQO'#ER",
  stateData: "$BT~O%yOS%zOSVOSWOS~OSWOU_OZrOk_Ol_Om_OqkOrkOs_Ot_OyTO|UO!PlO!R{O!YmO!fnO!vsO!yoO!zpO#QYO#VqO#}bO$PcO$QcO$RtO$]uO$_vO$ewO$kxO$oyO$qzO$s{O$u|O$w}O$z!OO$|!PO%O!QO%Q!RO%S!SO%qgO%wSO%}QO&PRO&Q`O&TPO&`VO&fZO&g[O&{aO~O%p%{P~P`Oo!TO&U!TO&V!VO~OSWOU_Ok_Ol_Om_OqkOrkOs_Ot_OyTO|UO!P.|O!YmO!f!YO!y.bO!z.cO#QYO#V.dO%wSO%}QO&PRO&Q`O&TPO&`VO&fZO&g[O&{aO~Ox&WP~P$}O{&WP~P$}O%}![Ox&bP~O!d!`O~OSWOU_Ok_Ol_Om_OqkOrkOs_Ot_OyTO|UO!PlO!YmO!f/QO!yoO!zpO#QYO#VqO%wSO%}QO&PRO&Q`O&TPO&`VO&fZO&g[O&{aO~OP!}OR!zO_!wOd#TOy!xO|!|O!m!hO!n!hO!p#PO#Q#QO%t!dO%u!hO&`!cO&a!fO&e!bO&g[O&h!bO&i!bO&j!bO&k!cO&l!cO&m!cO&n!dO&o!eO&p!gO&q!gO&r!hO&s!hO&t!hO&u!iO&v!jO&w!kO~O%v#RO&[#RO'V#RO'W#RO'X#RO'Y#RO'Z#RO'[#RO']#RO'^#RO'_#RO%p%WX%q%WX`%WX~P)WOh#VOj#UO&R#VO&z#XO~O#v#ZO#x#YO&|#ZO&}#XO~O%s#]O%}#]O&P#]O~O!f#aO!v#`O#}bO$PcO$QcO$R#bO~O!R#hO$]#cO$_#dO$e#eO$k#fO$o#gO$s#hO~P-VOa#iO~OSWOU_OZrOk_Ol_Om_OqkOrkOs_Ot_OyTO|UO!PlO!R{O!YmO!fnO!vsO!yoO!zpO#QYO#VqO#}bO$PcO$QcO$RtO$]uO$_vO$ewO$kxO$oyO$qzO$s{O$u|O$w}O$z!OO$|!PO%O!QO%Q!RO%S!SO%wSO%}QO&PRO&Q`O&TPO&`VO&fZO&g[O&{aO~O%p%oX%q%oX`%oX~P.ZO%qgO%p%{X`%{X~O!R#pO~P$}OSWO!v#`O~O!^#uO~P'aO[#zOf#{O%}#wO~O%s#|O%}#|O~Oa#iO!f#aO!v#`O~O!v$PO~OU$QO%w$QO%}$QO&P$QO~O&Q`O&{aO~Oy$XO%w$WO%}![O&P$WO~Oy$XO!^$^O%w$WO%}![O&P$WO~O%p$yX%q$yX`$yX~P$}Oo!TO&U!TO&V$cO~OP!}OR!zO_!wOd.qOy!xO|!|O!m!hO!n!hO!p#PO#Q#QO%t!dO%u!hO&`!cO&a!fO&e!bO&g[O&h!bO&i!bO&j!bO&k!cO&l!cO&m!cO&n!dO&o!eO&p!gO&q!gO&r!hO&s!hO&t!hO&u!iO&v!jO&w!kO~Oe$dOx&WX{&WX~P4wOx$gO~OSWO~O{$kO~O!i$lOe!hXx!hX~Oe$mOx&bX~Ox$oO~Oa#iO~P'aOP!}OR!zO_!wOy!xO|!|O!p#PO#Q#QOd#Oa!m#Oa!n#Oa%p#Oa%q#Oa%t#Oa%u#Oa&`#Oa&a#Oa&e#Oa&g#Oa&h#Oa&i#Oa&j#Oa&k#Oa&l#Oa&m#Oa&n#Oa&o#Oa&p#Oa&q#Oa&r#Oa&s#Oa&t#Oa&u#Oa&v#Oa&w#Oa`#Oa~O%v#Oa&[#Oa'V#Oa'W#Oa'X#Oa'Y#Oa'Z#Oa'[#Oa']#Oa'^#Oa'_#Oa~P8[OU%QOk%OO%s$}O%wSO%}$}O&PRO&e%PO~O!^%WO%r%SOx&xP~P$}OQ%XOP#haR#ha_#had#hay#ha|#ha!m#ha!n#ha!p#ha#Q#ha%p#ha%q#ha%t#ha%u#ha&`#ha&a#ha&e#ha&g#ha&h#ha&i#ha&j#ha&k#ha&l#ha&m#ha&n#ha&o#ha&p#ha&q#ha&r#ha&s#ha&t#ha&u#ha&v#ha&w#ha`#ha~O%v#ha&[#ha'V#ha'W#ha'X#ha'Y#ha'Z#ha'[#ha']#ha'^#ha'_#ha~P<WOU%ZOy%`O|%_O!v%dO!y%eO!z%eO!|%fO!}%bO%w%ZO%}%ZO&P%ZO&e%aO!m&dP~Oe%kO%q%kO%r%iO`&yP~P$}OU%ZOy%`O|%_O!v/RO!y.uO!z.uO!|.vO!}%bO%w%ZO%}%ZO&P%ZO&e.tO~Oh#VOj#UO&R#VO&z%uO~O#v#ZO#x#YO&|#ZO&}%uO~O!v%yO~O!f%zO!v%yO~O!v%{O~O`%{P~P`O%qgO%p%{a`%{a~Oa&XX~P4wOa&UO~P4wO!d&WO~OP!}OR!zO_!wOy!xO|!|O!p#PO#Q#QOd#Ta!m#Ta!n#Ta%p#Ta%q#Ta%t#Ta%u#Ta&`#Ta&a#Ta&e#Ta&g#Ta&h#Ta&i#Ta&j#Ta&k#Ta&l#Ta&m#Ta&n#Ta&o#Ta&p#Ta&q#Ta&r#Ta&s#Ta&t#Ta&u#Ta&v#Ta&w#Ta`#Ta~O%v#Ta&[#Ta'V#Ta'W#Ta'X#Ta'Y#Ta'Z#Ta'[#Ta']#Ta'^#Ta'_#Ta~PCZOP!}OR!zO_!wOy!xO|!|O!p#PO#Q#QOd#Ua!m#Ua!n#Ua%p#Ua%q#Ua%t#Ua%u#Ua&`#Ua&a#Ua&e#Ua&g#Ua&h#Ua&i#Ua&j#Ua&k#Ua&l#Ua&m#Ua&n#Ua&o#Ua&p#Ua&q#Ua&r#Ua&s#Ua&t#Ua&u#Ua&v#Ua&w#Ua`#Ua~O%v#Ua&[#Ua'V#Ua'W#Ua'X#Ua'Y#Ua'Z#Ua'[#Ua']#Ua'^#Ua'_#Ua~PFaO_&YOd]X%p]X%q]X`]X~Od&[O%pYa%qYa`Ya~Oy&`O!n&_O~Oa&dO!n&_O$a&eO~Oa&iO!n&_O$a&eO~Oa&mO!n&_O~O!n&_O&[&pO~Oy$XO%w$WO%}![O&P$WOx&ZP~O!i&vO&[&uO~Oe&yO$x&xO~O%p$ya%q$ya`$ya~P4wO%p%Pa%q%Pa`%Pa~P4wO%p%Ra%q%Ra`%Ra~P4wOx&Wa{&Wa~P$}Oe&|Ox&Wa{&Wa~Oe#hax#ha{#haa#ha!i#haT#ha!d#ha~P<WOe#Oax#Oa{#Oaa#Oa!i#OaT#Oa!d#Oa~P8[Oe#Tax#Ta{#Taa#Ta!i#TaT#Ta!d#Ta~PCZOe#Uax#Ua{#Uaa#Ua!i#UaT#Ua!d#Ua~PFaOU%ZOy%`O|%_O!v%dO!y%eO!z%eO!|%fO!}%bO%w%ZO%}%ZO&P%ZO&e%aO~O%}![Ox&ba~Oe'aOx&ba~O%p!ei%q!ei%v!ei&[!ei'V!ei'W!ei'X!ei'Y!ei'Z!ei'[!ei']!ei'^!ei'_!ei`!ei~P)WOP!}OR!zO_!wOd#TOy!xO|!|O!p#PO#Q#QO!m#Wi!n#Wi%p#Wi%q#Wi%t#Wi%u#Wi%v#Wi&[#Wi&`#Wi&a#Wi&g#Wi&k#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&s#Wi&t#Wi&u#Wi&v#Wi&w#Wi'V#Wi'W#Wi'X#Wi'Y#Wi'Z#Wi'[#Wi']#Wi'^#Wi'_#Wi`#Wi~O&e#Wi&h#Wi&i#Wi&j#Wi~P!#iO&e!bO&h!bO&i!bO&j!bO~P!#iOP!}OR!zO_!wOd#TOy!xO|!|O!p#PO#Q#QO&`!cO&e!bO&h!bO&i!bO&j!bO&k!cO&l!cO&m!cO!m#Wi!n#Wi%p#Wi%q#Wi%u#Wi%v#Wi&[#Wi&a#Wi&g#Wi&o#Wi&p#Wi&q#Wi&r#Wi&s#Wi&t#Wi&u#Wi&v#Wi&w#Wi'V#Wi'W#Wi'X#Wi'Y#Wi'Z#Wi'[#Wi']#Wi'^#Wi'_#Wi`#Wi~O%t#Wi&n#Wi~P!'PO%t!dO&n!dO~P!'POP!}OR!zO_!wOd#TOy!xO|!|O!p#PO#Q#QO%t!dO&`!cO&e!bO&g[O&h!bO&i!bO&j!bO&k!cO&l!cO&m!cO&n!dO!m#Wi!n#Wi%p#Wi%q#Wi%u#Wi%v#Wi&[#Wi&a#Wi&p#Wi&q#Wi&r#Wi&s#Wi&t#Wi&u#Wi&v#Wi&w#Wi'V#Wi'W#Wi'X#Wi'Y#Wi'Z#Wi'[#Wi']#Wi'^#Wi'_#Wi`#Wi~O&o#Wi~P!*aO&o!eO~P!*aOP!}OR!zO_!wOd#TOy!xO|!|O!p#PO#Q#QO%t!dO&`!cO&a!fO&e!bO&g[O&h!bO&i!bO&j!bO&k!cO&l!cO&m!cO&n!dO&o!eO!m#Wi!n#Wi%p#Wi%q#Wi%u#Wi%v#Wi&[#Wi&r#Wi&s#Wi&t#Wi&u#Wi&v#Wi&w#Wi'V#Wi'W#Wi'X#Wi'Y#Wi'Z#Wi'[#Wi']#Wi'^#Wi'_#Wi`#Wi~O&p#Wi&q#Wi~P!-nO&p!gO&q!gO~P!-nOP!}OR!zO_!wOd#TOy!xO|!|O!m!hO!n!hO!p#PO#Q#QO%t!dO%u!hO&`!cO&a!fO&e!bO&g[O&h!bO&i!bO&j!bO&k!cO&l!cO&m!cO&n!dO&o!eO&p!gO&q!gO&r!hO&s!hO&t!hO%p#Wi%q#Wi%v#Wi&[#Wi&v#Wi&w#Wi'V#Wi'W#Wi'X#Wi'Y#Wi'Z#Wi'[#Wi']#Wi'^#Wi'_#Wi`#Wi~O&u#Wi~P!1OO&u!iO~P!1OOP!}OR!zO_!wOy!xO|!|O!m!hO!n!hO!p#PO#Q#QO%t!dO%u!hO&`!cO&a!fO&e!bO&g[O&h!bO&i!bO&j!bO&k!cO&l!cO&m!cO&n!dO&o!eO&p!gO&q!gO&r!hO&s!hO&t!hO&u!iO&v!jO%p#Wi%q#Wi&w#Wi`#Wi~Od#TO%v#Wi&[#Wi'V#Wi'W#Wi'X#Wi'Y#Wi'Z#Wi'[#Wi']#Wi'^#Wi'_#Wi~P!4]Oe#jXx#jX~P4wO!i'cO~Oe'dOx&xX~Ox'fO~O!n'jOe&cX!m&cX!p&cXP&cXR&cXd&cXx&cXy&cX|&cX#Q&cX%t&cX%u&cX&`&cX&a&cX&e&cX&g&cX&h&cX&i&cX&j&cX&k&cX&l&cX&m&cX&n&cX&o&cX&p&cX&q&cX&r&cX&s&cX&t&cX&u&cX&v&cX&w&cX{&cX!s&cXa&cX%p&cX%q&cX`&cX!i&cXT&cX!d&cX~O_'iO~P!8POe'lO!p'nO!m&dXx&dX~O_&cX~P!8POx&dP~P! aO!m'rO~Oy'sO~O!^'uO~P! aOU%ZO%w%ZO%}%ZO&P%ZO~O{'xO~P4wO!i'yO`#rXe#rX%q#rX~P4wO!i'yO~O%r%iO`%eXe%eX%q%eX~P$}Oe%kO%q%kO`&yX~O`'}O~O%p%Ui%q%Ui`%Ui~P4wO!n'jOP&cXR&cXd&cXy&cX|&cX!m&cX!p&cX#Q&cX%p&cX%q&cX%t&cX%u&cX%v&cX&[&cX&`&cX&a&cX&e&cX&g&cX&h&cX&i&cX&j&cX&k&cX&l&cX&m&cX&n&cX&o&cX&p&cX&q&cX&r&cX&s&cX&t&cX&u&cX&v&cX&w&cX'V&cX'W&cX'X&cX'Y&cX'Z&cX'[&cX']&cX'^&cX'_&cX`&cXe&cXx&cX~O_'iO~P!=vO_&cX~P!=vO!p'nOP#ciR#ci_#cid#ciy#ci|#ci!m#ci!n#ci#Q#ci%p#ci%q#ci%t#ci%u#ci&`#ci&a#ci&e#ci&g#ci&h#ci&i#ci&j#ci&k#ci&l#ci&m#ci&n#ci&o#ci&p#ci&q#ci&r#ci&s#ci&t#ci&u#ci&v#ci&w#ci`#ci~O%v#ci&[#ci'V#ci'W#ci'X#ci'Y#ci'Z#ci'[#ci']#ci'^#ci'_#ci~P!AZOT(SO`(RO~P4wOT(UO`(TO~P4wO!v(YO~O!n&_O&[(dO~O!i(gO&[(fO~O`(hO~O&[(iO~OP!OiR!Oi_!Oid!Oiy!Oi|!Oi!m!Oi!n!Oi!p!Oi#Q!Oi%p!Oi%q!Oi%t!Oi%u!Oi&`!Oi&a!Oi&e!Oi&g!Oi&h!Oi&i!Oi&j!Oi&k!Oi&l!Oi&m!Oi&n!Oi&o!Oi&p!Oi&q!Oi&r!Oi&s!Oi&t!Oi&u!Oi&v!Oi&w!Oi`!Oi~O!W(jO%v!Oi&[!Oi'V!Oi'W!Oi'X!Oi'Y!Oi'Z!Oi'[!Oi']!Oi'^!Oi'_!Oi~P!EfOU(kOk(lOl(lOm(lOqkOrkOs(lOy(nO!^(uO%wSO%}![O&PRO&Q`O&`VO&{aO~Oe(qO%q(qO`&]P~P!HoOP!}OR!zO_!wOy!xO|!|O!p#PO#Q#QOd#Ti!m#Ti!n#Ti%p#Ti%q#Ti%t#Ti%u#Ti&`#Ti&a#Ti&e#Ti&g#Ti&h#Ti&i#Ti&j#Ti&k#Ti&l#Ti&m#Ti&n#Ti&o#Ti&p#Ti&q#Ti&r#Ti&s#Ti&t#Ti&u#Ti&v#Ti&w#Ti`#Ti~O%v#Ti&[#Ti'V#Ti'W#Ti'X#Ti'Y#Ti'Z#Ti'[#Ti']#Ti'^#Ti'_#Ti~P!I}Oa(yO%}#wO~O_({Od]a%p]a%q]a`]a~O%w(}O%}(}O&P(}O~Od)PO%pYi%qYi`Yi~Od)PO#y)QO%pYi%qYi`Yi~OU$QO%w$QO%}$QO&P$QO!m'PP~Ot)XO!^)YO$Y)YO%}![Ox'QP~O!i)ZOa'Oi`'Oie'Oi%q'Oi~Oy&`O~O!f)eO!vsO#}bO$PcO$QcO$R)fO%r%iO~Oe)aO%q)aO`'RP~P# tOa&dO~Oa&dO$a&eO~OU)hO!f)eO!vsO#}bO$PcO$QcO$R)fO%w)hO&P)hO~Oe)jO%q)jO`'SP~P#!wOa&iO~Oa&iO$a&eO~O!f)eO!vsO#}bO$PcO$QcO$R)fO~Oe)oO%q)oO`'UP~P#$QOa&mO~Oe)tOx&ZX~Ox)vO~Oe)|O$x){O~Oe%]ax%]a{%]a~P4wOx&Wi{&Wi~P$}OP!}OR!zO_!wOd.qOy!xO|!|O!p#PO#Q#QOe#Wix#Wi!m#Wi!n#Wi%t#Wi%u#Wi&`#Wi&a#Wi&g#Wi&k#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&s#Wi&t#Wi&u#Wi&v#Wi&w#Wi{#Wia#Wi%p#Wi%q#Wi`#Wi!i#WiT#Wi!d#Wi~O&e#Wi&h#Wi&i#Wi&j#Wi~P#%vO&e!bO&h!bO&i!bO&j!bO~P#%vOP!}OR!zO_!wOd.qOy!xO|!|O!p#PO#Q#QO&`!cO&e!bO&h!bO&i!bO&j!bO&k!cO&l!cO&m!cOe#Wix#Wi!m#Wi!n#Wi%u#Wi&a#Wi&g#Wi&o#Wi&p#Wi&q#Wi&r#Wi&s#Wi&t#Wi&u#Wi&v#Wi&w#Wi{#Wia#Wi%p#Wi%q#Wi`#Wi!i#WiT#Wi!d#Wi~O%t#Wi&n#Wi~P#)QO%t!dO&n!dO~P#)QOP!}OR!zO_!wOd.qOy!xO|!|O!p#PO#Q#QO%t!dO&`!cO&e!bO&g[O&h!bO&i!bO&j!bO&k!cO&l!cO&m!cO&n!dOe#Wix#Wi!m#Wi!n#Wi%u#Wi&a#Wi&p#Wi&q#Wi&r#Wi&s#Wi&t#Wi&u#Wi&v#Wi&w#Wi{#Wia#Wi%p#Wi%q#Wi`#Wi!i#WiT#Wi!d#Wi~O&o#Wi~P#,UO&o!eO~P#,UOP!}OR!zO_!wOd.qOy!xO|!|O!p#PO#Q#QO%t!dO&`!cO&a!fO&e!bO&g[O&h!bO&i!bO&j!bO&k!cO&l!cO&m!cO&n!dO&o!eOe#Wix#Wi!m#Wi!n#Wi%u#Wi&r#Wi&s#Wi&t#Wi&u#Wi&v#Wi&w#Wi{#Wia#Wi%p#Wi%q#Wi`#Wi!i#WiT#Wi!d#Wi~O&p#Wi&q#Wi~P#/VO&p!gO&q!gO~P#/VOP!}OR!zO_!wOd.qOy!xO|!|O!m!hO!n!hO!p#PO#Q#QO%t!dO%u!hO&`!cO&a!fO&e!bO&g[O&h!bO&i!bO&j!bO&k!cO&l!cO&m!cO&n!dO&o!eO&p!gO&q!gO&r!hO&s!hO&t!hOe#Wix#Wi&v#Wi&w#Wi{#Wia#Wi%p#Wi%q#Wi`#Wi!i#WiT#Wi!d#Wi~O&u#Wi~P#2ZO&u!iO~P#2ZOd.qOe#Wix#Wi{#Wia#Wi!i#WiT#Wi!d#Wi~P!4]Oe#cix#ci{#cia#ci!i#ciT#ci!d#ci~P!AZOe!eix!ei{!eia!ei%p!ei%q!ei`!ei!i!eiT!ei!d!ei~P4wO!W/POe!Oix!Oi{!Oia!Oi!i!OiT!Oi!d!Oi~P!EfOe#Tix#Ti{#Tia#Ti!i#TiT#Ti!d#Ti~P!I}O!p'nOe!hix!hi~O%}![Ox&bi~O!^*RO~P$}O!^%WO%r%SOx&xa~P$}Oe*TOx&xa~Oe#jax#ja~P4wO`*VO~O!m&dax&da~P! aOe*ZO!m&dax&da~O{*]O!p'nO!s*^O~Ox*_O~O!p'nOe!wa!m!waP!waR!wa_!wad!wax!way!wa|!wa!n!wa#Q!wa%t!wa%u!wa&`!wa&a!wa&e!wa&g!wa&h!wa&i!wa&j!wa&k!wa&l!wa&m!wa&n!wa&o!wa&p!wa&q!wa&r!wa&s!wa&t!wa&u!wa&v!wa&w!wa%p!wa%q!wa`!wa~O{!wa!s!waa!wa!i!waT!wa!d!wa~P#:eO!p'nOe!xa!m!xaP!xaR!xa_!xad!xax!xay!xa|!xa!n!xa#Q!xa%t!xa%u!xa&`!xa&a!xa&e!xa&g!xa&h!xa&i!xa&j!xa&k!xa&l!xa&m!xa&n!xa&o!xa&p!xa&q!xa&r!xa&s!xa&t!xa&u!xa&v!xa&w!xa%p!xa%q!xa`!xa~O{!xa!s!xaa!xa!i!xaT!xa!d!xa~P#=bO_'iOe!{a!m!{a!p!{aP!{aR!{ad!{ax!{ay!{a|!{a!n!{a#Q!{a%t!{a%u!{a&`!{a&a!{a&e!{a&g!{a&h!{a&i!{a&j!{a&k!{a&l!{a&m!{a&n!{a&o!{a&p!{a&q!{a&r!{a&s!{a&t!{a&u!{a&v!{a&w!{a%p!{a%q!{a`!{a~O{!{a!s!{aa!{a!i!{aT!{a!d!{a~P#@_Oe%kO%q%kO`&ya~O%v!wa&[!wa'V!wa'W!wa'X!wa'Y!wa'Z!wa'[!wa']!wa'^!wa'_!wa~P#:eO%v!xa&[!xa'V!xa'W!xa'X!xa'Y!xa'Z!xa'[!xa']!xa'^!xa'_!xa~P#=bO%v!{a&[!{a'V!{a'W!{a'X!{a'Y!{a'Z!{a'[!{a']!{a'^!{a'_!{a~P#@_O`*dO~O`*eO~O!i)ZOa'Oq`'Oqe'Oq%q'Oq~O&[*rO~Oa#iO!PlO~Oy*wO!P!_X!d!_X&a!_Xe!_Xx!_X~Ok*yOl*yO~Ox&_P~P!HoO!P+PO!d+OO&a*|O~O`%aXe%aX%q%aX~P!HoOe(qO%q(qO`&]X~O`+TO~O%}![O~O%p!eq%q!eq%v!eq&[!eq'V!eq'W!eq'X!eq'Y!eq'Z!eq'[!eq']!eq'^!eq'_!eq`!eq~P)WO%w+VO%}+VO&P+VO`&OP~O!i+^Oe$UX!m$UX~Oe+_O!m'PX~O!m+aO~O!i+bO~Oe+cOx'QX~Ox+eO~Ot+fO%}![O~O&g+iO~P! aO!i)ZO%p$[q%q$[q`$[q~O!i+kO~O`%kXe%kX%q%kX~P# tOe)aO%q)aO`'RX~O`+oO~Oe+pO!p'nOa$`a~Oy+rO`$gXe$gX%q$gX~O`%mXe%mX%q%mX~P#!wOe)jO%q)jO`'SX~O`+wO~O`%nXe%nX%q%nX~P#$QOe)oO%q)oO`'UX~O`+{O~O!p'nO%p$nq%q$nq`$nq~Oy$XO%w$WO%}![O&P$WOx&Za~Oe+}Ox&Za~O%p$rq%q$rq`$rq~P4wO!p'nO&[,PO~Oa#iO~P4wO$x,RO~Oe!eqx!eq{!eqa!eq%p!eq%q!eq`!eq!i!eqT!eq!d!eq~P4wOe#jix#ji~P4wO!^%WO%r%SOx&xi~P$}O!m,WO~O!p'nOe%ba!m%bax%baa%ba~O!m&dix&di~P! aOx,YO~O!p'nOe!xi!m!xiP!xiR!xi_!xid!xix!xiy!xi|!xi!n!xi#Q!xi%t!xi%u!xi&`!xi&a!xi&e!xi&g!xi&h!xi&i!xi&j!xi&k!xi&l!xi&m!xi&n!xi&o!xi&p!xi&q!xi&r!xi&s!xi&t!xi&u!xi&v!xi&w!xi%p!xi%q!xi`!xi~O{!xi!s!xia!xi!i!xiT!xi!d!xi~P$#hO`#rie#ri%q#ri~P4wO%v!xi&[!xi'V!xi'W!xi'X!xi'Y!xi'Z!xi'[!xi']!xi'^!xi'_!xi~P$#hO!i)ZOa'Oy`'Oye'Oy%q'Oy~O!i)ZO%p$[y%q$[y`$[y~O!p'nO%p$ny%q$ny`$ny~O%p$ry%q$ry`$ry~P4wO!p'nO&[,dO~Oa!Qq~P4wOe,fOx&_X~Ox,hO~O!P,lO!d,kO&a*|O~Oa#iO~P$}Oe(qO%q(qO`&]a~Od,pO`cXecX~Oe,qO`&OX~O`,sO~Od,tO%pYy%qYy`Yy~OU$QO%w$QO%}$QO&P$QO!m'Pa~Oe,wO!m'Pa~Ot)XO!^)YO$Y)YO%}![Ox'Qa~Oe,{Ox'Qa~O!i,}O~O!p'nOa$Za%p$Za%q$Za`$Zae$Za~O!^-PO~P! aOe)aO%q)aO`'Ra~Oe+pOa$`i~O%r%iOx'TP~Oe)jO%q)jO`'Sa~Oe)oO%q)oO`'Ua~Oy$XO%w$WO%}![O&P$WOx&Zi~O$x-XO~Oe#jqx#jq~P4wO!^%WO%r%SO~P$}O{-YO~P4wOe!uq!m!uq!p!uqP!uqR!uq_!uqd!uqx!uqy!uq|!uq!n!uq#Q!uq%t!uq%u!uq&`!uq&a!uq&e!uq&g!uq&h!uq&i!uq&j!uq&k!uq&l!uq&m!uq&n!uq&o!uq&p!uq&q!uq&r!uq&s!uq&t!uq&u!uq&v!uq&w!uq%p!uq%q!uq`!uq~O!i-ZO{!uq!s!uqa!uqT!uq!d!uq~P$.tO!i.zO%v!uq&[!uq'V!uq'W!uq'X!uq'Y!uq'Z!uq'[!uq']!uq'^!uq'_!uq~P$.tO!i)ZOa'O!R`'O!Re'O!R%q'O!R~O!i)ZO%p$[!R%q$[!R`$[!R~O!p'nO%p$n!R%q$n!R`$n!R~Ox-`O~Ox&_a~P!HoOe-bOx&_a~O`![ie![i%q![i~P4wO!d-gO~P4wO%w-hO%}-hO&P-hO~O%w+VO%}+VO&P+VO`&Oa~Oe-jO`&Oa~O!p'nO&k-mOe$Ui!m$Ui~OU$QO%w$QO%}$QO&P$QO!m'Pi~O!p'nO&[-pOe$Xix$Xi~Ot)XO!^)YO$Y)YO%}![Ox'Qi~O!p'nOa$Zi%p$Zi%q$Zi`$Zie$Zi~O!p'nO&[-tO`$cie$ci%q$cix$ci~Oe-uOx'TX~Ox-wO~O%p$r!R%q$r!R`$r!R~P4wO!i)ZOa'O!Z`'O!Ze'O!Z%q'O!Z~O%p$r!Z%q$r!Z`$r!Z~P4wOx&_i~P!HoO`![qe![q%q![q~P4wO!d.OO~P4wO%w+VO%}+VO&P+VO`&Oi~O&k-mOe$Uq!m$Uq~Ot)XO!^)YO$Y)YO%}![O~O!p'nO&[.VOe$Xqx$Xq~O!p'nOa$Zq%p$Zq%q$Zq`$Zqe$Zq~O%r%iOx'Ta~Oe.YOx'Ta~O!p'nOe!u!R!m!u!RP!u!RR!u!R_!u!Rd!u!Rx!u!Ry!u!R|!u!R!n!u!R#Q!u!R%t!u!R%u!u!R&`!u!R&a!u!R&e!u!R&g!u!R&h!u!R&i!u!R&j!u!R&k!u!R&l!u!R&m!u!R&n!u!R&o!u!R&p!u!R&q!u!R&r!u!R&s!u!R&t!u!R&u!u!R&v!u!R&w!u!R%p!u!R%q!u!R`!u!R~O{!u!R!s!u!Ra!u!R!i!u!RT!u!R!d!u!R~P$;TO%v!u!R&[!u!R'V!u!R'W!u!R'X!u!R'Y!u!R'Z!u!R'[!u!R']!u!R'^!u!R'_!u!R~P$;TO`![ye![y%q![y~P4wO%w+VO%}+VO&P+VO~O!p'nOe%ha!m%ha&k%ha~Oe$Xyx$Xy~P4wO`$cye$cy%q$cyx$cy~P4wO%r%iOx'Ti~O`![!Re![!R%q![!R~P4wOe$X!Rx$X!R~P4wO!^.sO~P$}O!^.xO~P@lOx,ZO~O!d.eO~O!d.wO~Oa#iO!P.|O~Oy/OO~OWV&h&q&p_l&{&Q&Tk%}~",
  goto: "!9{'VPPPPPPPPPP'WPP'^'dPPP'm'sPPP'{P*ZPPPP*_P,YPPPP*_._._PP*_PP*_0gP2fP2k3f3f3sP*_P4{5O5UP5U5`5U5c5UP*_P7j9nP9v:w;sPP<iP;s;sP;s;sP;s;sPP;sPP*_<oP<o>l*_*_P*_AvCZDlE{GWHaIhJmKpLq*_*_MpMpMp*_Ms! b! j! p*_! t*_*_!#a!$|!%S*_*_P!%`PP!%d!%m!&PP!&_PPP!&b!&t!'p!'x!(h!)UP!)^'WP'WP!)vP!*[!*k'WP!*y!+Y!+`!+d'WP!+g!+q'WP'WP'WP'WP'WPP'WP'WP'WP'WP'WP'W'W!+w'W!+z!,Q!,W!,^!,d!,j!,p!,v!,|!-W!-b!-h!-n!-x!.O!.b!.h!.n!.t!/O!/U!/`!/jPPPPPPPPPPP!/v!0PP!0XPPP!0[PPP!5X!5_!5h!6VP!6Y!6]!6mPP!6s!6v!8tPPPPPPPPPPPPPPPPPPP!9T!9WPPPP!9Z!9i!9l!9o!9r!9u!9xXfOg#i%XQ#yrR&]#zS#xr#zV(x&Y({+ZQ(z&YR+Y({Q+W(yV-i,q-j.R$p_OTU]glmopq|!O!R!S!`!l!m!n!o!p!q!r!s!t!u!v!x!|!}#S#U#Y#i#u$d%W%X%k&W&u&x&|'c'd'y(f(i){)}*R*T*^+O+P,P,R,V,d,k,l-X-g-p-t.O.V.a.b.c.d.e.f.g.h.i.j.k.l.m.n.o.p.s.w.|Q$VzQ&^#{`(l&U(n(q*w*|,f-b-}R+])QT#V`#W$q_OTU]glmopq|!O!R!S!`!l!m!n!o!p!q!r!s!t!u!v!x!|!}#S#U#Y#i#u$d%W%X%k&W&u&x&|'c'd'y(f(i){)}*R*T*^+O+P,P,R,V,d,k,l-X-g-p-t.O.V.a.b.c.d.e.f.g.h.i.j.k.l.m.n.o.p.s.w.|$p_OTU]glmopq|!O!R!S!`!l!m!n!o!p!q!r!s!t!u!v!x!|!}#S#U#Y#i#u$d%W%X%k&W&u&x&|'c'd'y(f(i){)}*R*T*^+O+P,P,R,V,d,k,l-X-g-p-t.O.V.a.b.c.d.e.f.g.h.i.j.k.l.m.n.o.p.s.w.|a(l&U(n(q*w*|,f-b-}$p_OTU]glmopq|!O!R!S!`!l!m!n!o!p!q!r!s!t!u!v!x!|!}#S#U#Y#i#u$d%W%X%k&W&u&x&|'c'd'y(f(i){)}*R*T*^+O+P,P,R,V,d,k,l-X-g-p-t.O.V.a.b.c.d.e.f.g.h.i.j.k.l.m.n.o.p.s.w.|Q%Q!wa(k&U(n(q*w*|,f-b-}$p_OTU]glmopq|!O!R!S!`!l!m!n!o!p!q!r!s!t!u!v!x!|!}#S#U#Y#i#u$d%W%X%k&W&u&x&|'c'd'y(f(i){)}*R*T*^+O+P,P,R,V,d,k,l-X-g-p-t.O.V.a.b.c.d.e.f.g.h.i.j.k.l.m.n.o.p.s.w.|T*v(j/PV#ol|.|W!]W$m'a*Pf$Y{}#h#p$X$^&y)t)|+}-T`(o&U(n(q*w*|,f-b-}W)U&`+c,{-qQ+U(uR+g)Yg$Y{}#h#p$X$^&y)t)|+}-TQ#jeQ$OtS$q!`.eQ&T#qQ&r$VQ&w$[Q'].rS(w&W.wS*v(j/PQ,Q)yQ,n+OQ-W,SQ-e,kQ-x-VQ.Q-gQ.[-yR.^.OR&V#rQ(s&UR+Q(qa(o&U(n(q*w*|,f-b-}R*x(k|]O]gopq!`!l!m!n!o!p!q!r!s!t!u!v#i#u%X&W`(m&U(n(q*w*|,f-b-}#s.aTUlm|!O!R!S!x!|!}#S#U#Y$d%W%k&u&x&|'c'd'y(f(i){)}*R*T*^+O+P,P,R,V,d,k,l-X-g-p-t.O.V.a.b.c.d.e.f.g.h.i.j.k.l.m.n.o.p.s.w.||XO]gopq!`!l!m!n!o!p!q!r!s!t!u!v#i#u%X&WS#sn/Q#r.{TUlm|!O!R!S!x!|!}#S#U#Y$d%W%k&u&x&|'c'd'y(f(i){)}*R*T*^+O+P,P,R,V,d,k,l-X-g-p-t.O.V.a.b.c.d.e.f.g.h.i.j.k.l.m.n.o.p.s.w.|R.}!YQ!^WV'`$m'a*P!Q%[!z$l%_%`%a%e&e&p'j'l's'u(d)Z*Z*r+^+i+p-P-Z-m.q/Od%p#T&v(g+b+k,}.t.u.x.zQ'v%fQ(Q.vR*W'i!Q%^!z$l%_%`%a%e&e&p'j'l's'u(d)Z*Z*r+^+i+p-P-Z-m.q/Od%q#T&v(g+b+k,}.t.u.x.zT'w%f.v!g%b!z#T$l%_%`%a%e&e&p&v'j'l's'u(d(g)Z*Z*r+^+b+i+k+p,}-P-Z-m.q.t.u.x.z/OX'k%[%^%p%q|]O]gopq!`!l!m!n!o!p!q!r!s!t!u!v#i#u%X&W#s.aTUlm|!O!R!S!x!|!}#S#U#Y$d%W%k&u&x&|'c'd'y(f(i){)}*R*T*^+O+P,P,R,V,d,k,l-X-g-p-t.O.V.a.b.c.d.e.f.g.h.i.j.k.l.m.n.o.p.s.w.||]O]gopq!`!l!m!n!o!p!q!r!s!t!u!v#i#u%X&Wd!o^$p$v$w$x$y$z${$|(v#r.aTUlm|!O!R!S!x!|!}#S#U#Y$d%W%k&u&x&|'c'd'y(f(i){)}*R*T*^+O+P,P,R,V,d,k,l-X-g-p-t.O.V.a.b.c.d.e.f.g.h.i.j.k.l.m.n.o.p.s.w.|!}.i!W#n#r$_$`$a%R%g%h%o%s%v&{'S'T'U'V'W'X'Y'['g)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._j!l^$p$s$t$u$v$w$x$y$z${$|(v#T.f!W#n#r$_$`$a%R%g%h%o%s%v&{'P'Q'R'S'T'U'V'W'X'Y'['g)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._h!m^$p$t$u$v$w$x$y$z${$|(v#R.g!W#n#r$_$`$a%R%g%h%o%s%v&{'Q'R'S'T'U'V'W'X'Y'['g)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._f!n^$p$u$v$w$x$y$z${$|(v#P.h!W#n#r$_$`$a%R%g%h%o%s%v&{'R'S'T'U'V'W'X'Y'['g)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._b!p^$p$w$x$y$z${$|(v!{.j!W#n#r$_$`$a%R%g%h%o%s%v&{'T'U'V'W'X'Y'['g)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._`!q^$p$x$y$z${$|(v!y.k!W#n#r$_$`$a%R%g%h%o%s%v&{'U'V'W'X'Y'['g)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._^!r^$p$y$z${$|(v!w.l!W#n#r$_$`$a%R%g%h%o%s%v&{'V'W'X'Y'['g)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._[!s^$p$z${$|(v!u.m!W#n#r$_$`$a%R%g%h%o%s%v&{'W'X'Y'['g)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._Y!t^$p${$|(v!s.n!W#n#r$_$`$a%R%g%h%o%s%v&{'X'Y'['g)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._W!u^$p$|(v!q.o!W#n#r$_$`$a%R%g%h%o%s%v&{'Y'['g)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._U!v^$p(v!o.p!W#n#r$_$`$a%R%g%h%o%s%v&{'['g)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._R%Q!wt!y^!a#t#v$p$r$s$t$u$v$w$x$y$z${$|&X(v#_$f!W#n#r$_$`$a$h$i$j%R%g%h%o%s%v&{'O'P'Q'R'S'T'U'V'W'X'Y'['^'g)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._Q%U!xV*S'd*T,VX%T!x'd*T,VT%Y!y$f$T!{^!W!a#n#r#t#v$_$`$a$h$i$j$p$r$s$t$u$v$w$x$y$z${$|%R%g%h%o%s%v&X&{'O'P'Q'R'S'T'U'V'W'X'Y'['^'g(v)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._$T#O^!W!a#n#r#t#v$_$`$a$h$i$j$p$r$s$t$u$v$w$x$y$z${$|%R%g%h%o%s%v&X&{'O'P'Q'R'S'T'U'V'W'X'Y'['^'g(v)w)y*O*Q*b*s*u,S,U,X,m,o-U-V-_-d-f-y.P.U.W.]._Q%m!}R'z%kS%j!}%k])`&d)a+r-u.Y.`T#Za#[Q)O&[Q+[)PR-l,tWfOg#i%XQ)c&dQ)l&iQ+l)aR+t)jicOdg#i%X&d&i&m)_)a)j)oR#^bQ#}sQ%x#`Q&c$PQ(X%yQ(Z%{R*i(YQ&b#}Q&h$RQ&l$SQ&o$TQ&q$UQ(W%xQ(^%|Q(a%}Q(c&OQ(e&PQ)^&cQ*h(XQ*k(ZR,^*iQ)S&_V,v+_,w-oQ$RvQ$SwQ$TxQ$UyQ%|#dQ%}#eQ&O#fQ&P#gX)R&_+_,w-oQ&a#}S(V%x&bQ)]&cS*g(W(XS*j(Z)^S,]*h*iQ,`*kR-],^Q)V&`V,z+c,{-qQ)[&aQ*f(VQ+j)]Q,[*gQ,_*jQ-[,]Q-^,`R-|-]Q&g$RQ&k$SS(]%|&hS(`%}&lQ*m(^R*o(aQ&f$RU([%|&g&hS*l(](^R,a*mQ)c&dQ+l)aQ-R+rV.X-u.Y.`Q&j$SU(_%}&k&lS*n(`(aR,b*oQ)l&iR+t)jT)i&i)jR+s)iQ&n$TS(b&O&oR*p(cQ)q&mR+x)oR#S^Q&Z#xR(|&ZQ,r+WR-k,rQ#W`R%t#WQ!UPR$b!UQ$e!WR&}$eQ)u&sR,O)uQ,g*zR-c,gQ*}(pR,j*}Q(r&US+R(r+SR+S(sQ'm%]S*['m+qR+q)gQ$n!^R'b$nQ'e%UR*U'eQ%l!}S'{%l'|R'|%mQ#[aR%w#[WdOg#i%XS#_d)_])_&d&i&m)a)j)oQ-n,uR.T-nQ+`)SR,x+`Q+d)VR,|+dQ)b&dS+m)b+nR+n)cQ-v-RR.Z-vQ)k&iS+u)k+vR+v)lQ)p&mS+y)p+zR+z)qUhO#i%XS#lh#mR#miQjOQ&R#iR'h%XUiO#i%XR#kgR+X(yW^Og#i%XS!WTUQ!a]U#nl|.|Q#rmS#topQ#vqQ$_!OQ$`!RQ$a!SQ$h.aS$i.b.cQ$j.dQ$p!`Q$r!lQ$s!mQ$t!nQ$u!oQ$v!pQ$w!qQ$x!rQ$y!sQ$z!tQ${!uQ$|!vW%R!x'd*T,VQ%g!|S%h!}%kQ%o#SQ%s#UQ%v#YQ&X#uU&{$d&|)}Q'O.fQ'P.gQ'Q.hQ'R.iQ'S.jQ'T.kQ'U.lQ'V.mQ'W.nQ'X.oQ'Y.pQ'[.eQ'^.sQ'g%WQ(v&WQ)w&uQ)y&xQ*O.wQ*Q'cQ*b'yQ*s(fQ*u(iQ,S){Q,U*RQ,X*^Q,m+OQ,o+PQ-U,PQ-V,RQ-_,dQ-d,kQ-f,lQ-y-XQ.P-gQ.U-pQ.W-tQ.].OR._.VQ!XTR!ZUQ#qlQ$[|R.r.|Q$Z{Q$]}Q&Q#hQ&S#pQ&s$XQ&z$^Q)z&yU+|)t+}-TR,T)|R&t$XR(t&US(p&U(qS*z(n*wQ,i*|V-a,f-b-}Q*{(nR,e*wR!_WY%]!z%`'j's/OQ%r#TQ'Z.qQ'_$lQ'o%_Q'q%aQ't%eQ(O.tQ(P.uQ)g&eQ)s&pQ)x&vU*Y'l*Z+pQ*a'uQ*c.xQ*q(dQ*t(gQ+h)ZQ,c*rQ,u+^Q,y+bQ-O+iQ-Q+kQ-r,}Q-s-PQ-z-ZQ-{.zR.S-mQ%c!zQ'p%`Q*X'jQ*`'sR.y/OR%V!xR%n!}`eOg#i%X&d&i)a)jT)n&m)oR)T&_R)W&`R)d&dR)m&iR-S+rR)r&m",
  nodeNames: "\u26A0 { { < ( FormatSpec None LineComment DocComment Program ImportDeclaration import pkg ImportPath Namespace . } { ImportList ImportName as , c String Escape Interpolation { Integer Float Char CString Escape Boolean true false null self VariableName TypeName ConstName ) ( ParenthesizedExpression ] [ ListExpression IfExpression if LetCondition const VariableDefinition ConstDefinition TupleBinding Block else MatchExpression match MatchBody MatchArm BindingPattern mut VariantPattern PatternArgs LiteralPattern ArithOp TuplePattern => ClosureExpression async ClosureParams ClosureParam : TypeName QualifiedType GenericType > < TypeArgs ? OptionalType ArrayType ; TupleType FunctionType fn PointerType HandleType shared weak AnyType any void UnaryExpression LogicOp ! BitOp BitOp HandleExpression AwaitExpression await BinaryExpression ArithOp ArithOp BitOp BitOp BitOp RangeOp CompareOp LogicOp LogicOp LogicOp CastExpression MemberExpression PropertyName TupleIndex DerefOp CallExpression ArgList Argument ArgumentName Block GenericExpression TypeArgs IndexExpression StructLiteral StructLiteralBody Entry FieldName TryExpression UnwrapExpression Escape Interpolation { link ImportAlias FunctionDeclaration Attribute @ AttributeName pub export unsafe FunctionName TypeParams TypeParam TypeDefinition ParamList Param own ReturnType ExternDeclaration extern StructDeclaration struct Implements implements StructBody FieldDeclaration EnumDeclaration enum EnumBody Variant VariantName VariantFields InterfaceDeclaration interface InterfaceBody FunctionSignature TypeAlias type TestDeclaration test VariableDeclaration var WhileStatement while ForStatement for in ReturnStatement return BreakStatement break ContinueStatement continue AssertStatement assert DeferStatement defer UnsafeBlock AssignStatement AssignOp ExpressionStatement",
  maxTerm: 291,
  context: trackContext,
  nodeProps: [
    ["openedBy", 16, "{", 40, "(", 43, "[", 75, "<"],
    ["closedBy", 17, "}", 41, ")", 44, "]", 76, ">"]
  ],
  skippedNodes: [0, 7, 8],
  repeatNodeCount: 23,
  tokenData: "3Z~RvXY#iYZ#w]^#ipq#iqr#|rs$Zuv$nvw${wx%bxy'kyz'pz{'u{|([|}(q}!O(v!O!P)]!P!Q)r!Q!R+m!R![-h![!].x!]!^.}!^!_/S!_!`/q!`!a0W!a!b0]!b!c0j!c!}0o!}#O1Q#P#Q1V#Q#R1[#R#S1i#T#V1i#V#W1z#W#o1i#o#p2e#p#q2j#q#r3P#r#s3U~#nR%y~XY#i]^#ipq#i~#|O%z~~$RP#Q~!_!`$U~$ZO&s~~$`P&Q~rs$c~$fPrs$i~$nO&{~~$sP&i~!_!`$v~${O'Z~~%QQ&g~vw%W!_!`%]~%]O&u~~%bO'[~~%eVOY%zZw%zx#O%z#O#P&V#P;'S%z;'S;=`'e<%lO%z~%}Pwx&Q~&VOm~~&YUOY%zZ#i%z#i#j&l#j;'S%z;'S;=`'e<%lO%z~&oQwx&Q#o#p&u~&xVOY&uZw&ux#q&u#q#r%z#r;'S&u;'S;=`'_<%lO&u~'bP;=`<%l&u~'hP;=`<%l%z~'pOy~~'uOx~~'zQ&e~uv(Q!_!`(V~(VO&j~~([O'X~~(aQ&k~uv(g!_!`(l~(lO&l~~(qO'V~~(vOe~~({Q&`~uv)R!_!`)W~)WO&m~~)]O'W~~)bP_~!O!P)e~)jP&p~!_!`)m~)rO&q~~)wQ&h~!P!Q)}!_!`+h~*SUV~OY*fZ!P*f!P!Q*}!Q;'S*f;'S;=`*w<%lO*f~*kSV~OY*fZ;'S*f;'S;=`*w<%lO*f~*zP;=`<%l*f~+USW~V~OY*}Z;'S*};'S;=`+b<%lO*}~+eP;=`<%l*}~+mO'Y~~+rZk~!O!P,e!Q![-h!d!e-|!g!h,|!q!r.[!z!{.g#R#S-h#U#V-|#X#Y,|#c#d.[#l#m.g~,hP!Q![,k~,pSl~!Q![,k!g!h,|#R#S,k#X#Y,|~-PR{|-Y}!O-Y!Q![-`~-]P!Q![-`~-ePl~!Q![-`~-mTk~!O!P,e!Q![-h!g!h,|#R#S-h#X#Y,|~.RRk~!Q!R-|!R!S-|#R#S-|~.aQk~!Q!Y.[#R#S.[~.lSk~!Q![.g!c!i.g#R#S.g#T#Z.g~.}O!i~~/SO!s~~/XQ!n~!^!_/_!_!`/l~/dP&n~!_!`/g~/lO'_~~/qO&t~~/vQ&[`!_!`/|!`!a0R~0RO&r~W0WO!dW~0]O!m~~0bP!p~!a!b0e~0jO&w~~0oO#}~~0tS&P~!Q![0o!c!}0o#R#S0o#T#o0o~1VO|~~1[O{~~1aP&o~!_!`1d~1iO'^~~1nS%}~!Q![1i!c!}1i#R#S1i#T#o1i~2PT%}~rs2`!Q![1i!c!}1i#R#S1i#T#o1i~2eO&T~~2jOa~~2oQ&a~!_!`2u#p#q2z~2zO']~~3PO&v~~3UO`~~3ZO&f~",
  tokenizers: [uniTokens, 3, 4, new import_lr2.LocalTokenGroup("#P~RRrs[#O#Pa#o#p!y~aO&z~~dUOYvZ#iv#i#j{#j;'Sv;'S;=`!s<%lOv~{Oh~~!QPh~#o#p!T~!WVOY!TZr!Ts#q!T#q#rv#r;'S!T;'S;=`!m<%lO!T~!pP;=`<%l!T~!vP;=`<%lv~#OOj~~", 92, 233), new import_lr2.LocalTokenGroup("#]~RRrs[#O#Pm#o#p#V~_Prsb~ePrsh~mO&}~~pUOY!SZ#i!S#i#j!X#j;'S!S;'S;=`#P<%lO!S~!XO#v~~!^P#v~#o#p!a~!dVOY!aZr!as#q!a#q#r!S#r;'S!a;'S;=`!y<%lO!a~!|P;=`<%l!a~#SP;=`<%l!S~#[O#x~~", 104, 274), new import_lr2.LocalTokenGroup("y~RQrsX#O#P^~^O&V~~aSOYmZ;'Sm;'S;=`r<%lOm~rOo~~uP;=`<%lm~", 40, 236)],
  topRules: { "Program": [0, 9] },
  specialized: [{ term: 231, get: (value, stack) => specializeCap(value, stack) << 1, external: specializeCap }, { term: 229, get: (value) => spec_identifier[value] || -1 }],
  tokenPrec: 7858
});

// src/highlight.js
var import_highlight = require("@lezer/highlight");
var uniHighlighting = (0, import_highlight.styleTags)({
  "if else match while for in break continue return await defer": import_highlight.tags.controlKeyword,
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
