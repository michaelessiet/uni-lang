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
var newline = 212;
var fieldName = 213;
var memberKw = 214;
var structBrace = 1;
var blockBrace = 2;
var genericOpen = 3;
var closureOpen = 4;
var FormatSpec = 5;
var shiftRight = 215;
var greaterEqual = 216;
var shiftRightAssign = 217;
var constIdent = 218;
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
var _while = 171;
var _for = 173;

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
var spec_identifier = { __proto__: null, import: 22, pkg: 25, as: 40, c: 45, true: 66, false: 68, null: 70, self: 72, if: 94, const: 98, else: 108, match: 112, mut: 120, async: 136, fn: 168, shared: 174, weak: 176, any: 180, void: 182, await: 198, link: 261, pub: 272, unsafe: 274, own: 288, extern: 294, struct: 298, implements: 302, enum: 310, interface: 322, type: 330, test: 334, var: 338, while: 342, for: 346, in: 348, return: 352, break: 356, continue: 360, assert: 364, defer: 368 };
var parser = import_lr2.LRParser.deserialize({
  version: 14,
  states: "!EQO$eQROOO$lO`O'#CzOOQP'#DR'#DROOQP'#DS'#DSOOQP'#DT'#DTO&kQRO'#DWO&rQRO'#DZOOQP'#Dn'#DnO&yQQO'#DsO'RQQO'#DqOOQP'#E]'#E]OOQP'#E_'#E_OOQP'#E`'#E`O'WQRO'#E[O+QQTO'#G`OOQP'#HZ'#HZO,QOWO'#CsO,`QRO'#FVOOQO'#Gn'#GnO,|QQO'#ISO-gQQO'#FUOOQP'#HT'#HTO0nQRO'#GvO0{QRO'#HSO0{QRO'#HSQOQQOOOOQP'#C|'#C|O1WQRO'#D[O$wQRO'#DeO1_QRO'#DqO1gQRO'#EaO'WQRO'#EaO'WQRO'#EbO1nQQO'#CfO1yQRO'#ISO2RQQO'#G]O2^QQO'#FdO2cQQO'#FfO2cQQO'#FlO2cQQO'#FrO2cQQO'#FvO2qQQO'#FxO2vQQO'#FzO1WQRO'#F|O3UQQO'#GOO3gQRO'#GROOQP'#GT'#GTOOQP'#GV'#GVO$wQRO'#GXO$wQRO'#GZOOOO'#Gd'#GdO3tO`O,59fOOQP,59f,59fO6VQRO'#H_O6dQQO,59rO6iQRO'#DqO6nQQO,59uOOQO'#D`'#D`O6sQQO'#DtO7OQQO'#HiO7WQQO,5:_O7]QRO,5:]O9sQTO,5:vOOQP'#Ee'#EeOOQP'#Ef'#EfOOQP'#Eg'#EgOOQP'#Eh'#EhOOQP'#Ei'#EiOOQP'#Ej'#EjOOQP'#Ek'#EkOOQP'#El'#ElOOQP'#Em'#EmOOQP'#En'#EnO'WQRO,5;OO'WQRO,5;OO'WQRO,5;OO'WQRO,5;OO'WQRO,5;OO'WQRO,5;OO'WQRO,5;OO'WQRO,5;OO'WQRO,5;OO'WQRO,5;OO'WQRO,5;OO:jQRO,5;[O;RQRO'#EuO=rQTO,5;`O>iQQO'#EzOOQP,5;e,5;eO$wQRO,5;gO?dQRO'#E}OOQP,5;h,5;hOOQP,5;l,5;lOOQP,5;m,5;mOOQP'#G_'#G_O$wQRO,5<xO?tQQO,5;ZO$wQRO'#CuOOOO'#Gc'#GcO@lOWO,59_OOQP,59_,59_OOQO'#FX'#FXOOQO,5;q,5;qOOQO-E:l-E:lO1yQRO,5>nO@zQQO,5>nOAPQQO,5>nOAXQQO,5<OO2cQQO,5<QO2cQQO,5<WO2cQQO,5<^O2cQQO,5<bO2vQQO,5<fOA^QRO'#DcOOQP,5;p,5;pOOQP,5=b,5=bOOQP-E:t-E:tOAeQRO,5=nOApQRO'#H`OOQO'#H`'#H`O2vQQO'#D^O-gQQO,59vOAwQRO,5:POBOQQO,5:]ODdQTO,5:{O'WQRO,5:{OGjQTO,5:|OOQP'#Cj'#CjOHaQRO'#CiOHrQRO,59QO1tQQO,59QO2qQQO,59QOOQO'#F['#F[OIQQQO,5>nOOQP,5<w,5<wO1yQRO,5<OOOQO'#F_'#F_OIYQQO,5<QOIeQQO,5<WOIpQQO,5<^OIxQSO,5<bO-gQQO,5<dOOQO'#Da'#DaOJQQQO'#DbOOQO'#Ha'#HaOJcQSO,5<fO-gQQO,5<hOJkQQO,5<jO2vQQO,5<jOJsQRO,5<mOKQQRO,5<sOK_QRO,5<uOOOO-E:b-E:bOOQP1G/Q1G/QOKlQRO,5=yOKvQQO,5=yOLRQRO,5;`OOQP1G/^1G/^OLiQRO,5:vOMPQRO,5:{OMgQRO,5:|OOQP1G/a1G/aOM}QQO,5:`ONuQQO,5>TON}QQO,5>TOOQO1G/y1G/yO! VQTO1G/wOOQP1G/w1G/wO!${QTO1G0jO!%]QTO1G0jO!(iQTO1G0jO!(sQTO1G0jO!+|QTO1G0jO!,TQTO1G0jO!/WQTO1G0jO!/bQTO1G0jO!2kQTO1G0jO!2rQTO1G0jO!5VQTO1G0jOOQP'#Eq'#EqOOQP'#Er'#ErOOQP'#Es'#EsOOQP1G0v1G0vO!6PQRO'#EvOOQO'#Ew'#EwO!6ZQQO'#EvO!6`QQO'#IPO!6hQQO,5;aO$wQRO'#EvOA^QRO'#ExOOQP1G0z1G0zOOQP'#Dv'#DvO!9`QRO'#HjO!9gQQO'#HkO!9uQRO'#HjOM}QQO'#EOO!9|QQO'#EQOM}QQO'#ETOOQP'#Hj'#HjO!:TQQO,5;fO!:YQQO'#ERO!:_QQO'#EUO!:fQQO'#EXO!:tQRO1G1RO!:{QRO'#FOOOQO'#FP'#FPO!;]QQO'#FOO!;bQRO'#GmO!;rQRO'#IQO!;rQRO'#IQO!;}QQO,5;iO!<SQRO1G2dO!?fQTO'#HjO!?mQTO'#HjO!BTQTO1G0uO!BzQRO,59aOOOO-E:a-E:aOOQP1G.y1G.yOIQQQO1G4YO1yQRO1G4YO!CUQQO1G4YO1yQRO1G1jOIYQQO1G1lOIeQQO1G1rOIpQQO1G1xO!CZQSO1G1|O!CcQSO1G2QO!CkQQO,59}O!CpQSO,59xO!FUQTO1G/bO!G|QRO'#DgOOQP1G/k1G/kO7]QRO1G/wO!JjQTO1G0gO!KaQQO,59TO!KiQRO,59TO!KzQQO1G.lO!LVQRO1G.lO!LeQRO1G.lO!LvQQO'#F]O!MXQQO'#F`O!MjQRO1G4YO!M{QQO1G4YOIQQQO1G1jO!NfQRO'#FjOM}QQO'#FhOOQP1G1l1G1lO!NsQQO1G1lO!NxQQO1G1lO# lQRO'#FnOOQP1G1r1G1rO# yQQO1G1rO#!OQQO1G1rO#!iQRO'#FtOOQP1G1x1G1xO#!vQQO1G1xOM}QQO1G1|O!C^QSO1G1|OOQP1G2O1G2OO#!{QQO'#HbO##TQQO,59|O$wQRO1G2QO?tQQO1G2QOOQP1G2S1G2SO$wQRO1G2UO2vQQO1G2UO##YQQO1G2UO##bQRO,5=PO##oQRO1G3eOOQO-E:c-E:cO#&`QRO1G0jO#&pQRO1G0jO#)mQRO1G0jO#)wQRO1G0jO#,qQRO1G0jO#,xQRO1G0jO#/lQRO1G0jO#/vQRO1G0jO#2pQRO1G0jO#2wQRO1G0jO#3OQRO1G0jO#3iQRO1G0uO#4PQRO1G/wO#4pQRO1G/bO#5ZQRO1G0gO#5qQQO1G/zOOQO,5=V,5=VO#5|QQO1G3oOOQO-E:i-E:iO#6UQRO,5;bO#6]QRO,5>kO#6jQQO,5>kOOQP1G0{1G0{O#6rQRO,5;bO#6|QQO,5;dO!:fQQO,5:cO>iQQO'#D{OOQP,5:d,5:dO#7RQQO,5>VO#7]QQO,5>VOOQP,5:i,5:iO#7hQQO,5:jO#7sQQO,5:lO#:_QRO,5:oOOQP1G1Q1G1QO!9|QQO,5:mO#=XQRO,5:pOM}QQO,5:pO#@RQRO,5:sOOQP,5:s,5:sOOQP7+&m7+&mO$wQRO,5;jOOQP,5=X,5=XOOQP-E:k-E:kO#@fQRO,5>lOOQP1G1T1G1TO#@qQTO,5:oO#AhQTO,5:pO#B_QTO,5:sOOOO1G.{1G.{O#CUQQO1G.{O#CZQRO7+)tO!M{QQO7+)tOIQQQO7+)tO1yQRO7+)tOIQQQO7+'UOOQP7+'W7+'WO!NsQQO7+'WO!NxQQO7+'WOOQP7+'^7+'^O# yQQO7+'^O#!OQQO7+'^OOQP7+'d7+'dO#!vQQO7+'dOM}QQO7+'hO#ClQSO7+'hO$wQRO7+'lO?tQQO7+'lOOQP1G/i1G/iO$wQRO1G/dO#CqQQO7+$|O#CyQQO'#DkOOQO'#Dm'#DmO#D[QQO'#DmO#DdQQO'#DoOOQO'#He'#HeO#DkQQO'#DhO#DsQRO'#GiO#EQQRO'#HdO#EQQRO'#HdO#E]QQO,5:RO#EbQQO'#DiO#EgQTO7+%cOOQP7+%c7+%cOOQP,5<{,5<{O#FgQQO'#CnOOQP1G.o1G.oO!KaQQO1G.oOOQP-E:_-E:_OOQP'#FT'#FTOOQP7+$W7+$WO!KzQQO7+$WO2qQQO7+$WO#FuQQO'#F^O#GQQQO'#ITO#GYQQO,5;wO#G_QQO'#FaO#GdQQO'#IUO#GlQQO,5;zOOQO'#Fa'#FaO#GqQQO'#FaO#GyQQO'#FcOOQP7+)t7+)tO#HQQRO7+'UO!M{QQO7+'UO,kQQO'#ISO#H`QQO'#FkO#HeQRO'#GrO#HrQRO'#IVO#HrQRO'#IVO#H}QQO,5<UO1bQQO'#ISO2UQQO'#ISO#ISQQO,5<SOOQP'#Fp'#FpO#I_QRO'#FoO#ImQRO'#GtO#IzQRO'#IWO#IzQRO'#IWO#JVQQO,5<YOOQP'#Fu'#FuO#J[QRO'#GuO#JiQRO'#IYO#JiQRO'#IYO#JtQQO,5<`O#JyQRO7+'hO#KXQQO,5=|O#KjQQO,5=|OOQO1G/h1G/hO#KrQRO7+'lO#LPQSO7+'lO#LXQRO7+'pO#L`QQO7+'pO$wQRO7+'pO2vQQO7+'pP$wQRO'#GeO#LeQRO7+%cP#EbQQO'#GkO#MUQRO1G0|O$wQRO1G0|OOQO,5=W,5=WO#M`QRO1G4VOOQO-E:j-E:jOOQP1G1O1G1OOOQP1G/}1G/}O#MmQQO,5:gO#MrQQO,5=UO#NTQQO1G3qOOQO-E:h-E:hOOQP1G0U1G0UO$wQRO1G0UOOQP1G0W1G0WO#N_QQO1G0XO$!yQRO1G0[O$#^QRO1G1UO$#kQTO1G0[OOOO7+$g7+$gOOQP<<M`<<M`O$$bQRO<<M`O!M{QQO<<M`OIQQQO<<M`O$$sQRO<<JpO!M{QQO<<JpOOQP<<Jr<<JrO!NsQQO<<JrOOQP<<Jx<<JxO# yQQO<<JxOOQP<<KO<<KOO$%RQRO<<KSOM}QQO<<KSO$%aQRO<<KWO$%nQSO<<KWO$%vQRO7+%OOOQP<<Hh<<HhO#DdQQO'#DlOOQO,5:V,5:VOOQO,5:X,5:XO$%}QQO'#HfO$&VQQO,5:ZO!GOQQO'#GhO$&[QQO,5:SO$&dQRO,5:SOOQP,5=T,5=TOOQP-E:g-E:gO$&kQRO,5>OOOQP1G/m1G/mOOQO,5:T,5:TO$&vQQO'#CoO$'RQQO'#HVO$'ZQQO,59YOOQP7+$Z7+$ZP1tQQO'#GaOOQP<<Gr<<GrO$'`QRO<<GrOM}QQO,5;xO$'nQQO,5>oO$(PQQO,5>oOOQO1G1c1G1cO?tQQO,5;{O$(XQQO,5>pO$(jQQO,5>pOOQP1G1f1G1fOOQO,5;{,5;{O$(rQQO,5;{O$(wQRO,5;}O$)]QQO,5;}OOQP<<Jp<<JpO?tQQO,5<VOOQP,5=^,5=^OOQP-E:p-E:pO$)dQRO,5>qOOQP1G1p1G1pOM}QQO'#GjO$)oQQO1G1nO$)wQRO'#FqOOQP,5<Z,5<ZOOQP,5=`,5=`OOQP-E:r-E:rO$*PQRO,5>rOOQP1G1t1G1tOOQP,5=a,5=aOOQP-E:s-E:sO$*[QRO,5>tOOQP1G1z1G1zOOQO,5=Q,5=QO$*gQQO1G3hOOQO-E:d-E:dO$wQRO<<KWOOQP<<K[<<K[O$wQRO<<K[O#LXQRO<<K[O$*xQQO<<K[O$*}QRO7+&hP$+XQRO'#GlOOQP1G0R1G0RO$+cQRO7+%pO$.PQRO7+%sO$.dQTO7+%sOOQPANBzANBzO$/^QROANBzO!M{QQOANBzOOQPAN@[AN@[O$/oQROAN@[OOQPAN@^AN@^OOQPAN@dAN@dO$/}QROAN@nO$wQROAN@rO$0]QQO,5:WO$0bQQO,5>QO$0iQQO,5>QOOQO1G/u1G/uOOQO,5=S,5=SOOQO-E:f-E:fO$&dQRO1G/nO$0qQRO1G/nOOQP1G/n1G/nO$1OQQO,59ZO$1ZQQO,5=qO$1iQQO,5=qOOQP1G.t1G.tO!KzQQOAN=^O$1qQQO1G1dOOQO,5=[,5=[O$2PQQO1G4ZOOQO-E:n-E:nO$2bQSO1G1gOOQO,5=],5=]O$2pQQO1G4[OOQO-E:o-E:oO?tQQO1G1gO$3RQRO1G1iOM}QQO1G1iO$3gQTO1G1qO$3{QQO'#IXO$4TQQO,5<]P2vQQO'#GfO$4YQROAN@rO#LXQROAN@vOOQPAN@vAN@vO$wQROAN@vOOQP<<I[<<I[OM}QQO<<I_OOQPG28fG28fO$4gQROG28fOOQPG25vG25vO$4xQROG26^OOQO1G/r1G/rOOQO,5=R,5=RO$5VQQO1G3lOOQO-E:e-E:eO$5^QRO7+%YOOQP7+%Y7+%YOOQO1G.u1G.uOOQO,5<|,5<|O$5kQQO1G3]OOQO-E:`-E:`OOQPG22xG22xOM}QQO'#GoO$5yQQO7+'OP2cQQO'#GpO$wQRO7+'RP$6UQQO'#GqO$6dQSO7+'RO$6rQRO7+'TO$wQRO7+']O$7WQRO,5>sO$7`QQO,5>sOOQP1G1w1G1wOOQPG26bG26bO#LXQROG26bO$9}QROAN>yO$:bQTOAN>yOOQPLD.QLD.QP!GOQQO'#GgP$;XQQO'#GbO$;dQQO,5=ZOOQO-E:m-E:mO$;rQRO<<JmO$wQRO<<JmO$;|QRO<<JwOOQO,5=_,5=_O$<^QRO1G4_OOQO-E:q-E:qOOQPLD+|LD+|O$<fQROAN@XP!NaQRO'#GsO$wQRO'#E[O$<pQRO'#EaO$wQRO'#EaO$wQRO'#EbO$&dQRO,5:]O$wQRO,5;OO$wQRO,5;OO$wQRO,5;OO$wQRO,5;OO$wQRO,5;OO$wQRO,5;OO$wQRO,5;OO$wQRO,5;OO$wQRO,5;OO$wQRO,5;OO$wQRO,5;OOM}QQO,5;ZO-gQQO,59vO$wQRO,5:{O?tQQO'#ETO$<wQQO'#EUO!:fQQO'#EXO$&dQRO1G/wO?tQQO,5:pO$=OQQO1G0XO?tQQO<<I_O$=TQQO'#DqO1WQRO'#D[O$=YQQO,5:]O!9|QQO,5:mO$=_QQO7+$|O6iQRO'#DqO$=gQQO'#ER",
  stateData: "$=w~O%tOS%uOSVOSWOS~OSWOU_OZqOk_Ol_Om_OqjOrjOs_Ot_OyTO|UO!PkO!RzO!YlO!fmO!vrO!ynO!zoO#QYO#VpO#zaO#|bO#}sO$XtO$ZuO$avO$gwO$kxO$myO$ozO$q{O$s|O$v}O$x!OO$z!PO$|!QO%O!RO%lfO%rSO%xQO%zRO%{`O&OPO&ZVO&aZO&b[O~O%k%vP~P`Oo!SO&P!SO&Q!UO~OSWOU_Ok_Ol_Om_OqjOrjOs_Ot_OyTO|UO!P.iO!YlO!f!XO!y-}O!z.OO#QYO#V.PO%rSO%xQO%zRO%{`O&OPO&ZVO&aZO&b[O~Ox&RP~P$wO{&RP~P$wO%x!ZOx&]P~O!d!_O~OSWOU_Ok_Ol_Om_OqjOrjOs_Ot_OyTO|UO!PkO!YlO!f.mO!ynO!zoO#QYO#VpO%rSO%xQO%zRO%{`O&OPO&ZVO&aZO&b[O~OP!|OR!yO_!vOd#SOy!wO|!{O!m!gO!n!gO!p#OO#Q#PO%o!cO%p!gO&Z!bO&[!eO&`!aO&b[O&c!aO&d!aO&e!aO&f!bO&g!bO&h!bO&i!cO&j!dO&k!fO&l!fO&m!gO&n!gO&o!gO&p!hO&q!iO&r!jO~O%q#QO&V#QO&}#QO'O#QO'P#QO'Q#QO'R#QO'S#QO'T#QO'U#QO'V#QO%k%SX%l%SX`%SX~P(zOh#UOj#TO%|#UO&u#WO~O%n#XO%x#XO%z#XO~O!f#]O!v#[O#zaO#|bO#}#^O~O!R#dO$X#_O$Z#`O$a#aO$g#bO$k#cO$o#dO~P,kOa#eO~OSWOU_OZqOk_Ol_Om_OqjOrjOs_Ot_OyTO|UO!PkO!RzO!YlO!fmO!vrO!ynO!zoO#QYO#VpO#zaO#|bO#}sO$XtO$ZuO$avO$gwO$kxO$myO$ozO$q{O$s|O$v}O$x!OO$z!PO$|!QO%O!RO%rSO%xQO%zRO%{`O&OPO&ZVO&aZO&b[O~O%k%jX%l%jX`%jX~P-lO%lfO%k%vX`%vX~O!R#lO~P$wOSWO!v#[O~O!^#qO~P'WO[#vOf#wO%x#sO~O%n#xO%x#xO~Oa#eO!f#]O!v#[O~O!v#{O~OU#|O%r#|O%x#|O%z#|O~O%{`O~Oy$TO%r$SO%x!ZO%z$SO~Oy$TO!^$YO%r$SO%x!ZO%z$SO~O%k$uX%l$uX`$uX~P$wOo!SO&P!SO&Q$_O~OP!|OR!yO_!vOd.^Oy!wO|!{O!m!gO!n!gO!p#OO#Q#PO%o!cO%p!gO&Z!bO&[!eO&`!aO&b[O&c!aO&d!aO&e!aO&f!bO&g!bO&h!bO&i!cO&j!dO&k!fO&l!fO&m!gO&n!gO&o!gO&p!hO&q!iO&r!jO~Oe$`Ox&RX{&RX~P4POx$cO~OSWO~O{$gO~O!i$hOe!hXx!hX~Oe$iOx&]X~Ox$kO~Oa#eO~P'WOP!|OR!yO_!vOy!wO|!{O!p#OO#Q#POd#Oa!m#Oa!n#Oa%k#Oa%l#Oa%o#Oa%p#Oa&Z#Oa&[#Oa&`#Oa&b#Oa&c#Oa&d#Oa&e#Oa&f#Oa&g#Oa&h#Oa&i#Oa&j#Oa&k#Oa&l#Oa&m#Oa&n#Oa&o#Oa&p#Oa&q#Oa&r#Oa`#Oa~O%q#Oa&V#Oa&}#Oa'O#Oa'P#Oa'Q#Oa'R#Oa'S#Oa'T#Oa'U#Oa'V#Oa~P7dOU$|Ok$zO%n$yO%rSO%x$yO%zRO&`${O~O!^%SO%m%OOx&sP~P$wOQ%TOP#haR#ha_#had#hay#ha|#ha!m#ha!n#ha!p#ha#Q#ha%k#ha%l#ha%o#ha%p#ha&Z#ha&[#ha&`#ha&b#ha&c#ha&d#ha&e#ha&f#ha&g#ha&h#ha&i#ha&j#ha&k#ha&l#ha&m#ha&n#ha&o#ha&p#ha&q#ha&r#ha`#ha~O%q#ha&V#ha&}#ha'O#ha'P#ha'Q#ha'R#ha'S#ha'T#ha'U#ha'V#ha~P;`OU%VOy%[O|%ZO!v%`O!y%aO!z%aO!|%bO!}%^O%r%VO%x%VO%z%VO&`%]O!m&_P~Oe%gO%l%gO%m%eO`&tP~P$wOU%VOy%[O|%ZO!v.nO!y.bO!z.bO!|.cO!}%^O%r%VO%x%VO%z%VO&`.aO~Oh#UOj#TO%|#UO&u%qO~O!v%sO~O!f%tO!v%sO~O!v%uO~O`%vP~P`O%lfO%k%va`%va~Oa&SX~P4POa&OO~P4PO!d&QO~OP!|OR!yO_!vOy!wO|!{O!p#OO#Q#POd#Ta!m#Ta!n#Ta%k#Ta%l#Ta%o#Ta%p#Ta&Z#Ta&[#Ta&`#Ta&b#Ta&c#Ta&d#Ta&e#Ta&f#Ta&g#Ta&h#Ta&i#Ta&j#Ta&k#Ta&l#Ta&m#Ta&n#Ta&o#Ta&p#Ta&q#Ta&r#Ta`#Ta~O%q#Ta&V#Ta&}#Ta'O#Ta'P#Ta'Q#Ta'R#Ta'S#Ta'T#Ta'U#Ta'V#Ta~PBTOP!|OR!yO_!vOy!wO|!{O!p#OO#Q#POd#Ua!m#Ua!n#Ua%k#Ua%l#Ua%o#Ua%p#Ua&Z#Ua&[#Ua&`#Ua&b#Ua&c#Ua&d#Ua&e#Ua&f#Ua&g#Ua&h#Ua&i#Ua&j#Ua&k#Ua&l#Ua&m#Ua&n#Ua&o#Ua&p#Ua&q#Ua&r#Ua`#Ua~O%q#Ua&V#Ua&}#Ua'O#Ua'P#Ua'Q#Ua'R#Ua'S#Ua'T#Ua'U#Ua'V#Ua~PEZO_&SOd]X%k]X%l]X`]X~Od&UO%kYa%lYa`Ya~Oy&YO!n&XO~Oa&^O!n&XO$]&_O~Oa&cO!n&XO$]&_O~Oa&gO!n&XO~O!n&XO&V&jO~Oy$TO%r$SO%x!ZO%z$SOx&UP~O!i&pO&V&oO~Oe&sO$t&rO~O%k$ua%l$ua`$ua~P4PO%k${a%l${a`${a~P4PO%k$}a%l$}a`$}a~P4POx&Ra{&Ra~P$wOe&vOx&Ra{&Ra~Oe#hax#ha{#haa#ha!i#haT#ha~P;`Oe#Oax#Oa{#Oaa#Oa!i#OaT#Oa~P7dOe#Tax#Ta{#Taa#Ta!i#TaT#Ta~PBTOe#Uax#Ua{#Uaa#Ua!i#UaT#Ua~PEZOU%VOy%[O|%ZO!v%`O!y%aO!z%aO!|%bO!}%^O%r%VO%x%VO%z%VO&`%]O~O%x!ZOx&]a~Oe'ZOx&]a~O%k!ei%l!ei%q!ei&V!ei&}!ei'O!ei'P!ei'Q!ei'R!ei'S!ei'T!ei'U!ei'V!ei`!ei~P(zOP!|OR!yO_!vOd#SOy!wO|!{O!p#OO#Q#PO!m#Wi!n#Wi%k#Wi%l#Wi%o#Wi%p#Wi%q#Wi&V#Wi&Z#Wi&[#Wi&b#Wi&f#Wi&g#Wi&h#Wi&i#Wi&j#Wi&k#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&}#Wi'O#Wi'P#Wi'Q#Wi'R#Wi'S#Wi'T#Wi'U#Wi'V#Wi`#Wi~O&`#Wi&c#Wi&d#Wi&e#Wi~P!!VO&`!aO&c!aO&d!aO&e!aO~P!!VOP!|OR!yO_!vOd#SOy!wO|!{O!p#OO#Q#PO&Z!bO&`!aO&c!aO&d!aO&e!aO&f!bO&g!bO&h!bO!m#Wi!n#Wi%k#Wi%l#Wi%p#Wi%q#Wi&V#Wi&[#Wi&b#Wi&j#Wi&k#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&}#Wi'O#Wi'P#Wi'Q#Wi'R#Wi'S#Wi'T#Wi'U#Wi'V#Wi`#Wi~O%o#Wi&i#Wi~P!%mO%o!cO&i!cO~P!%mOP!|OR!yO_!vOd#SOy!wO|!{O!p#OO#Q#PO%o!cO&Z!bO&`!aO&b[O&c!aO&d!aO&e!aO&f!bO&g!bO&h!bO&i!cO!m#Wi!n#Wi%k#Wi%l#Wi%p#Wi%q#Wi&V#Wi&[#Wi&k#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&}#Wi'O#Wi'P#Wi'Q#Wi'R#Wi'S#Wi'T#Wi'U#Wi'V#Wi`#Wi~O&j#Wi~P!(}O&j!dO~P!(}OP!|OR!yO_!vOd#SOy!wO|!{O!p#OO#Q#PO%o!cO&Z!bO&[!eO&`!aO&b[O&c!aO&d!aO&e!aO&f!bO&g!bO&h!bO&i!cO&j!dO!m#Wi!n#Wi%k#Wi%l#Wi%p#Wi%q#Wi&V#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&}#Wi'O#Wi'P#Wi'Q#Wi'R#Wi'S#Wi'T#Wi'U#Wi'V#Wi`#Wi~O&k#Wi&l#Wi~P!,[O&k!fO&l!fO~P!,[OP!|OR!yO_!vOd#SOy!wO|!{O!m!gO!n!gO!p#OO#Q#PO%o!cO%p!gO&Z!bO&[!eO&`!aO&b[O&c!aO&d!aO&e!aO&f!bO&g!bO&h!bO&i!cO&j!dO&k!fO&l!fO&m!gO&n!gO&o!gO%k#Wi%l#Wi%q#Wi&V#Wi&q#Wi&r#Wi&}#Wi'O#Wi'P#Wi'Q#Wi'R#Wi'S#Wi'T#Wi'U#Wi'V#Wi`#Wi~O&p#Wi~P!/lO&p!hO~P!/lOP!|OR!yO_!vOy!wO|!{O!m!gO!n!gO!p#OO#Q#PO%o!cO%p!gO&Z!bO&[!eO&`!aO&b[O&c!aO&d!aO&e!aO&f!bO&g!bO&h!bO&i!cO&j!dO&k!fO&l!fO&m!gO&n!gO&o!gO&p!hO&q!iO%k#Wi%l#Wi&r#Wi`#Wi~Od#SO%q#Wi&V#Wi&}#Wi'O#Wi'P#Wi'Q#Wi'R#Wi'S#Wi'T#Wi'U#Wi'V#Wi~P!2yOe#jXx#jX~P4PO!i']O~Oe'^Ox&sX~Ox'`O~O!n'dOe&^X!m&^X!p&^XP&^XR&^Xd&^Xx&^Xy&^X|&^X#Q&^X%o&^X%p&^X&Z&^X&[&^X&`&^X&b&^X&c&^X&d&^X&e&^X&f&^X&g&^X&h&^X&i&^X&j&^X&k&^X&l&^X&m&^X&n&^X&o&^X&p&^X&q&^X&r&^X{&^X!s&^Xa&^X%k&^X%l&^X`&^X!i&^XT&^X~O_'cO~P!6mOe'fO!p'hO!m&_Xx&_X~O_&^X~P!6mOx&_P~PM}O!m'lO~Oy'mO~O!^'oO~PM}OU%VO%r%VO%x%VO%z%VO~O{'rO~P4PO!i'sO`#rXe#rX%l#rX~P4PO!i'sO~O%m%eO`%aXe%aX%l%aX~P$wOe%gO%l%gO`&tX~O`'wO~O%k%Qi%l%Qi`%Qi~P4PO!n'dOP&^XR&^Xd&^Xy&^X|&^X!m&^X!p&^X#Q&^X%k&^X%l&^X%o&^X%p&^X%q&^X&V&^X&Z&^X&[&^X&`&^X&b&^X&c&^X&d&^X&e&^X&f&^X&g&^X&h&^X&i&^X&j&^X&k&^X&l&^X&m&^X&n&^X&o&^X&p&^X&q&^X&r&^X&}&^X'O&^X'P&^X'Q&^X'R&^X'S&^X'T&^X'U&^X'V&^X`&^Xe&^Xx&^X~O_'cO~P!<aO_&^X~P!<aO!p'hOP#ciR#ci_#cid#ciy#ci|#ci!m#ci!n#ci#Q#ci%k#ci%l#ci%o#ci%p#ci&Z#ci&[#ci&`#ci&b#ci&c#ci&d#ci&e#ci&f#ci&g#ci&h#ci&i#ci&j#ci&k#ci&l#ci&m#ci&n#ci&o#ci&p#ci&q#ci&r#ci`#ci~O%q#ci&V#ci&}#ci'O#ci'P#ci'Q#ci'R#ci'S#ci'T#ci'U#ci'V#ci~P!?tOT'|O`'{O~P4PO!v(QO~O!n&XO&V([O~O!i(_O&V(^O~O`(`O~O&V(aO~OP!OiR!Oi_!Oid!Oiy!Oi|!Oi!m!Oi!n!Oi!p!Oi#Q!Oi%k!Oi%l!Oi%o!Oi%p!Oi&Z!Oi&[!Oi&`!Oi&b!Oi&c!Oi&d!Oi&e!Oi&f!Oi&g!Oi&h!Oi&i!Oi&j!Oi&k!Oi&l!Oi&m!Oi&n!Oi&o!Oi&p!Oi&q!Oi&r!Oi`!Oi~O!W(bO%q!Oi&V!Oi&}!Oi'O!Oi'P!Oi'Q!Oi'R!Oi'S!Oi'T!Oi'U!Oi'V!Oi~P!CuOU(cOk(dOl(dOm(dOqjOrjOs(dOy(fO!^(mO%rSO%x!ZO%zRO%{`O&ZVO~Oe(iO%l(iO`&WP~P!GOOP!|OR!yO_!vOy!wO|!{O!p#OO#Q#POd#Ti!m#Ti!n#Ti%k#Ti%l#Ti%o#Ti%p#Ti&Z#Ti&[#Ti&`#Ti&b#Ti&c#Ti&d#Ti&e#Ti&f#Ti&g#Ti&h#Ti&i#Ti&j#Ti&k#Ti&l#Ti&m#Ti&n#Ti&o#Ti&p#Ti&q#Ti&r#Ti`#Ti~O%q#Ti&V#Ti&}#Ti'O#Ti'P#Ti'Q#Ti'R#Ti'S#Ti'T#Ti'U#Ti'V#Ti~P!HZOa(qO%x#sO~O_(sOd]a%k]a%l]a`]a~O%r(uO%x(uO%z(uO~Od(wO%kYi%lYi`Yi~Od(wO#v(xO%kYi%lYi`Yi~OU#|O%r#|O%x#|O%z#|O!m&wP~Ot)PO!^)QO$U)QO%x!ZOx&xP~O!i)ROa&vi`&vie&vi%l&vi~Oy&YO~O!f)]O!vrO#zaO#|bO#})^O%m%eO~Oe)XO%l)XO`&yP~P!NQOa&^O~Oa&^O$]&_O~OU)`O!f)]O!vrO#zaO#|bO#})^O%r)`O%z)`O~Oe)bO%l)bO`&zP~P# QOa&cO~Oa&cO$]&_O~O!f)]O!vrO#zaO#|bO#})^O~Oe)gO%l)gO`&|P~P#!WOa&gO~Oe)lOx&UX~Ox)nO~Oe)tO$t)sO~Oe%Xax%Xa{%Xa~P4POx&Ri{&Ri~P$wOP!|OR!yO_!vOd.^Oy!wO|!{O!p#OO#Q#POe#Wix#Wi!m#Wi!n#Wi%o#Wi%p#Wi&Z#Wi&[#Wi&b#Wi&f#Wi&g#Wi&h#Wi&i#Wi&j#Wi&k#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi{#Wia#Wi%k#Wi%l#Wi`#Wi!i#WiT#Wi~O&`#Wi&c#Wi&d#Wi&e#Wi~P##yO&`!aO&c!aO&d!aO&e!aO~P##yOP!|OR!yO_!vOd.^Oy!wO|!{O!p#OO#Q#PO&Z!bO&`!aO&c!aO&d!aO&e!aO&f!bO&g!bO&h!bOe#Wix#Wi!m#Wi!n#Wi%p#Wi&[#Wi&b#Wi&j#Wi&k#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi{#Wia#Wi%k#Wi%l#Wi`#Wi!i#WiT#Wi~O%o#Wi&i#Wi~P#'QO%o!cO&i!cO~P#'QOP!|OR!yO_!vOd.^Oy!wO|!{O!p#OO#Q#PO%o!cO&Z!bO&`!aO&b[O&c!aO&d!aO&e!aO&f!bO&g!bO&h!bO&i!cOe#Wix#Wi!m#Wi!n#Wi%p#Wi&[#Wi&k#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi{#Wia#Wi%k#Wi%l#Wi`#Wi!i#WiT#Wi~O&j#Wi~P#*RO&j!dO~P#*ROP!|OR!yO_!vOd.^Oy!wO|!{O!p#OO#Q#PO%o!cO&Z!bO&[!eO&`!aO&b[O&c!aO&d!aO&e!aO&f!bO&g!bO&h!bO&i!cO&j!dOe#Wix#Wi!m#Wi!n#Wi%p#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi{#Wia#Wi%k#Wi%l#Wi`#Wi!i#WiT#Wi~O&k#Wi&l#Wi~P#-PO&k!fO&l!fO~P#-POP!|OR!yO_!vOd.^Oy!wO|!{O!m!gO!n!gO!p#OO#Q#PO%o!cO%p!gO&Z!bO&[!eO&`!aO&b[O&c!aO&d!aO&e!aO&f!bO&g!bO&h!bO&i!cO&j!dO&k!fO&l!fO&m!gO&n!gO&o!gOe#Wix#Wi&q#Wi&r#Wi{#Wia#Wi%k#Wi%l#Wi`#Wi!i#WiT#Wi~O&p#Wi~P#0QO&p!hO~P#0QOd.^Oe#Wix#Wi{#Wia#Wi!i#WiT#Wi~P!2yOe#cix#ci{#cia#ci!i#ciT#ci~P!?tOe!eix!ei{!eia!ei%k!ei%l!ei`!ei!i!eiT!ei~P4PO!W.lOe!Oix!Oi{!Oia!Oi!i!OiT!Oi~P!CuOe#Tix#Ti{#Tia#Ti!i#TiT#Ti~P!HZO!p'hOe!hix!hi~O%x!ZOx&]i~O!^)yO~P$wO!^%SO%m%OOx&sa~P$wOe){Ox&sa~Oe#jax#ja~P4PO`)}O~O!m&_ax&_a~PM}Oe*RO!m&_ax&_a~O{*TO!p'hO!s*UO~Ox*VO~O!p'hOe!wa!m!waP!waR!wa_!wad!wax!way!wa|!wa!n!wa#Q!wa%o!wa%p!wa&Z!wa&[!wa&`!wa&b!wa&c!wa&d!wa&e!wa&f!wa&g!wa&h!wa&i!wa&j!wa&k!wa&l!wa&m!wa&n!wa&o!wa&p!wa&q!wa&r!wa%k!wa%l!wa`!wa~O{!wa!s!waa!wa!i!waT!wa~P#7xO!p'hOe!xa!m!xaP!xaR!xa_!xad!xax!xay!xa|!xa!n!xa#Q!xa%o!xa%p!xa&Z!xa&[!xa&`!xa&b!xa&c!xa&d!xa&e!xa&f!xa&g!xa&h!xa&i!xa&j!xa&k!xa&l!xa&m!xa&n!xa&o!xa&p!xa&q!xa&r!xa%k!xa%l!xa`!xa~O{!xa!s!xaa!xa!i!xaT!xa~P#:rO_'cOe!{a!m!{a!p!{aP!{aR!{ad!{ax!{ay!{a|!{a!n!{a#Q!{a%o!{a%p!{a&Z!{a&[!{a&`!{a&b!{a&c!{a&d!{a&e!{a&f!{a&g!{a&h!{a&i!{a&j!{a&k!{a&l!{a&m!{a&n!{a&o!{a&p!{a&q!{a&r!{a%k!{a%l!{a`!{a~O{!{a!s!{aa!{a!i!{aT!{a~P#=lOe%gO%l%gO`&ta~O%q!wa&V!wa&}!wa'O!wa'P!wa'Q!wa'R!wa'S!wa'T!wa'U!wa'V!wa~P#7xO%q!xa&V!xa&}!xa'O!xa'P!xa'Q!xa'R!xa'S!xa'T!xa'U!xa'V!xa~P#:rO%q!{a&V!{a&}!{a'O!{a'P!{a'Q!{a'R!{a'S!{a'T!{a'U!{a'V!{a~P#=lO`*[O~O!i)ROa&vq`&vqe&vq%l&vq~O&V*iO~Oa#eO!PkO~Oy*nO!d!_X&[!_Xe!_Xx!_X~Ok*pOl*pO~Ox&YP~P!GOO!d*uO&[*sO~O`%]Xe%]X%l%]X~P!GOOe(iO%l(iO`&WX~O`*yO~O%x!ZO~O%k!eq%l!eq%q!eq&V!eq&}!eq'O!eq'P!eq'Q!eq'R!eq'S!eq'T!eq'U!eq'V!eq`!eq~P(zO%r*{O%x*{O%z*{O`%yP~O!i+SOe$QX!m$QX~Oe+TO!m&wX~O!m+VO~O!i+WO~Oe+XOx&xX~Ox+ZO~Ot+[O%x!ZO~O&b+_O~PM}O!i)RO%k$Wq%l$Wq`$Wq~O!i+aO~O`%fXe%fX%l%fX~P!NQOe)XO%l)XO`&yX~O`+eO~Oe+fO!p'hOa$[a~Oy+hO`$cXe$cX%l$cX~O`%hXe%hX%l%hX~P# QOe)bO%l)bO`&zX~O`+mO~O`%iXe%iX%l%iX~P#!WOe)gO%l)gO`&|X~O`+qO~O!p'hO%k$jq%l$jq`$jq~Oy$TO%r$SO%x!ZO%z$SOx&Ua~Oe+sOx&Ua~O%k$nq%l$nq`$nq~P4PO!p'hO&V+uO~Oa#eO~P4PO$t+wO~Oe!eqx!eq{!eqa!eq%k!eq%l!eq`!eq!i!eqT!eq~P4POe#jix#ji~P4PO!^%SO%m%OOx&si~P$wO!m+|O~O!p'hOe%^a!m%^ax%^aa%^a~O!m&_ix&_i~PM}Ox,OO~O!p'hOe!xi!m!xiP!xiR!xi_!xid!xix!xiy!xi|!xi!n!xi#Q!xi%o!xi%p!xi&Z!xi&[!xi&`!xi&b!xi&c!xi&d!xi&e!xi&f!xi&g!xi&h!xi&i!xi&j!xi&k!xi&l!xi&m!xi&n!xi&o!xi&p!xi&q!xi&r!xi%k!xi%l!xi`!xi~O{!xi!s!xia!xi!i!xiT!xi~P#NdO`#rie#ri%l#ri~P4PO%q!xi&V!xi&}!xi'O!xi'P!xi'Q!xi'R!xi'S!xi'T!xi'U!xi'V!xi~P#NdO!i)ROa&vy`&vye&vy%l&vy~O!i)RO%k$Wy%l$Wy`$Wy~O!p'hO%k$jy%l$jy`$jy~O%k$ny%l$ny`$ny~P4PO!p'hO&V,YO~Oa!Qq~P4POe,[Ox&YX~Ox,^O~O!d,aO&[*sO~Oa#eO~P$wOe(iO%l(iO`&Wa~Od,dO`cXecX~Oe,eO`%yX~O`,gO~Od,hO%kYy%lYy`Yy~OU#|O%r#|O%x#|O%z#|O!m&wa~Oe,kO!m&wa~Ot)PO!^)QO$U)QO%x!ZOx&xa~Oe,oOx&xa~O!i,qO~O!p'hOa$Va%k$Va%l$Va`$Vae$Va~O!^,sO~PM}Oe)XO%l)XO`&ya~Oe+fOa$[i~O%m%eOx&{P~Oe)bO%l)bO`&za~Oe)gO%l)gO`&|a~Oy$TO%r$SO%x!ZO%z$SOx&Ui~O$t,{O~Oe#jqx#jq~P4PO!^%SO%m%OO~P$wO{,|O~P4POe!uq!m!uq!p!uqP!uqR!uq_!uqd!uqx!uqy!uq|!uq!n!uq#Q!uq%o!uq%p!uq&Z!uq&[!uq&`!uq&b!uq&c!uq&d!uq&e!uq&f!uq&g!uq&h!uq&i!uq&j!uq&k!uq&l!uq&m!uq&n!uq&o!uq&p!uq&q!uq&r!uq%k!uq%l!uq`!uq~O!i,}O{!uq!s!uqa!uqT!uq~P$+jO!i.gO%q!uq&V!uq&}!uq'O!uq'P!uq'Q!uq'R!uq'S!uq'T!uq'U!uq'V!uq~P$+jO!i)ROa&v!R`&v!Re&v!R%l&v!R~O!i)RO%k$W!R%l$W!R`$W!R~O!p'hO%k$j!R%l$j!R`$j!R~Ox-SO~Ox&Ya~P!GOOe-UOx&Ya~O`![ie![i%l![i~P4PO%r-YO%x-YO%z-YO~O%r*{O%x*{O%z*{O`%ya~Oe-[O`%ya~O!p'hO&f-_Oe$Qi!m$Qi~OU#|O%r#|O%x#|O%z#|O!m&wi~O!p'hO&V-bOe$Tix$Ti~Ot)PO!^)QO$U)QO%x!ZOx&xi~O!p'hOa$Vi%k$Vi%l$Vi`$Vie$Vi~O!p'hO&V-fO`$_ie$_i%l$_ix$_i~Oe-gOx&{X~Ox-iO~O%k$n!R%l$n!R`$n!R~P4PO!i)ROa&v!Z`&v!Ze&v!Z%l&v!Z~O%k$n!Z%l$n!Z`$n!Z~P4POx&Yi~P!GOO`![qe![q%l![q~P4PO%r*{O%x*{O%z*{O`%yi~O&f-_Oe$Qq!m$Qq~Ot)PO!^)QO$U)QO%x!ZO~O!p'hO&V-tOe$Tqx$Tq~O!p'hOa$Vq%k$Vq%l$Vq`$Vqe$Vq~O%m%eOx&{a~Oe-wOx&{a~O!p'hOe!u!R!m!u!RP!u!RR!u!R_!u!Rd!u!Rx!u!Ry!u!R|!u!R!n!u!R#Q!u!R%o!u!R%p!u!R&Z!u!R&[!u!R&`!u!R&b!u!R&c!u!R&d!u!R&e!u!R&f!u!R&g!u!R&h!u!R&i!u!R&j!u!R&k!u!R&l!u!R&m!u!R&n!u!R&o!u!R&p!u!R&q!u!R&r!u!R%k!u!R%l!u!R`!u!R~O{!u!R!s!u!Ra!u!R!i!u!RT!u!R~P$7hO%q!u!R&V!u!R&}!u!R'O!u!R'P!u!R'Q!u!R'R!u!R'S!u!R'T!u!R'U!u!R'V!u!R~P$7hO%r*{O%x*{O%z*{O~O!p'hOe%ca!m%ca&f%ca~Oe$Tyx$Ty~P4PO`$_ye$_y%l$_yx$_y~P4PO%m%eOx&{i~Oe$T!Rx$T!R~P4PO!^.`O~P$wO!^.eO~P?tOx,PO~O!d.QO~O!d.dO~Oa#eO!P.iO~Oy.kO~OWV&c&l&k_l&O%xk~",
  goto: "!6k&}PPPPPPPPPP'OPP'U'[PPP'e'kPPP'sP)|PPPP*QP+vPPPP*Q-v-vPP*QPP*Q/yP1sP1x2s2s3QP*QP4S4V4]P4]4g4]4j4]P*QP6l8kP8s9t:pPP;fP:p:pP:p:pP:p:pPP:pPP*Q;lP;l=d*Q*QP*Q@dArCODYE`FdGfHfIdJ`*Q*QKYKYKY*QK]LuL}MT*QMX*Q*QNo!!V!!]*Q*QP!!i!!r!#UP!#dPP!#g!#y!$u!$}!%m!&ZP!&c'OP'OP!&{P!'a!'p'OP!(O!(_!(e!(i'OP!(l!(v'OP'OP'OP'OP'OPP'OP'OP'OP'OP'OP'O'O!(|'O!)P!)V!)]!)c!)i!)o!)u!){!*R!*]!*g!*m!*s!*}!+a!+g!+m!+s!+}!,T!,_!,iPPPPPPPPPPP!,u!-OP!-WPPP!-ZPPP!1w!1}!2W!2uP!2x!2{!3]PP!3c!3f!5dPPPPPPPPPPPPPPPPPPP!5s!5vP!5y!6X!6[!6_!6b!6e!6hXeOf#e%TQ#uqR&V#vS#tq#vV(p&S(s+PQ(r&SR+O(sQ*|(qV-Z,e-[-p$f_OTU]fklnop{}!Q!R!_!k!l!m!n!o!p!q!r!s!t!u!w!{!|#R#T#e#q$`%S%T%g&Q&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.iQ$RyQ&W#w`(d&O(f(i*n*s,[-U-oR+R(xT#U`#V$g_OTU]fklnop{}!Q!R!_!k!l!m!n!o!p!q!r!s!t!u!w!{!|#R#T#e#q$`%S%T%g&Q&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.i$f_OTU]fklnop{}!Q!R!_!k!l!m!n!o!p!q!r!s!t!u!w!{!|#R#T#e#q$`%S%T%g&Q&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.ia(d&O(f(i*n*s,[-U-o$f_OTU]fklnop{}!Q!R!_!k!l!m!n!o!p!q!r!s!t!u!w!{!|#R#T#e#q$`%S%T%g&Q&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.iQ$|!va(c&O(f(i*n*s,[-U-o$f_OTU]fklnop{}!Q!R!_!k!l!m!n!o!p!q!r!s!t!u!w!{!|#R#T#e#q$`%S%T%g&Q&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.iT*m(b.lV#kk{.iW![W$i'Z)wf$Uz|#d#l$T$Y&s)l)t+s,w`(g&O(f(i*n*s,[-U-oW(|&Y+X,o-cQ*z(mR+])Qg$Uz|#d#l$T$Y&s)l)t+s,wQ#fdQ#zsS$m!_.QQ%}#mQ&l$RQ&q$WQ'V._S(o&Q.dS*m(b.lQ+v)qQ,c*uQ,z+xQ-X,aQ-j,yR-y-kR&P#nQ(k&OR*v(ia(g&O(f(i*n*s,[-U-oR*o(c|]O]fnop!_!k!l!m!n!o!p!q!r!s!t!u#e#q%T&Q`(e&O(f(i*n*s,[-U-o#i-|TUkl{}!Q!R!w!{!|#R#T$`%S%g&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.i|XO]fnop!_!k!l!m!n!o!p!q!r!s!t!u#e#q%T&QS#om.m#h.hTUkl{}!Q!R!w!{!|#R#T$`%S%g&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.iR.j!XQ!]WV'Y$i'Z)w!Q%W!y$h%Z%[%]%a&_&j'd'f'm'o([)R*R*i+S+_+f,s,}-_.^.kd%l#S&p(_+W+a,q.a.b.e.gQ'p%bQ'z.cR*O'c!Q%Y!y$h%Z%[%]%a&_&j'd'f'm'o([)R*R*i+S+_+f,s,}-_.^.kd%m#S&p(_+W+a,q.a.b.e.gT'q%b.c!g%^!y#S$h%Z%[%]%a&_&j&p'd'f'm'o([(_)R*R*i+S+W+_+a+f,q,s,}-_.^.a.b.e.g.kX'e%W%Y%l%m|]O]fnop!_!k!l!m!n!o!p!q!r!s!t!u#e#q%T&Q#i-|TUkl{}!Q!R!w!{!|#R#T$`%S%g&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.i|]O]fnop!_!k!l!m!n!o!p!q!r!s!t!u#e#q%T&Qd!n^$l$r$s$t$u$v$w$x(n#h-|TUkl{}!Q!R!w!{!|#R#T$`%S%g&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.i!s.U!V#j#n$Z$[$]$}%c%d%k%o&u&|&}'O'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zj!k^$l$o$p$q$r$s$t$u$v$w$x(n!y.R!V#j#n$Z$[$]$}%c%d%k%o&u&y&z&{&|&}'O'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zh!l^$l$p$q$r$s$t$u$v$w$x(n!w.S!V#j#n$Z$[$]$}%c%d%k%o&u&z&{&|&}'O'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zf!m^$l$q$r$s$t$u$v$w$x(n!u.T!V#j#n$Z$[$]$}%c%d%k%o&u&{&|&}'O'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zb!o^$l$s$t$u$v$w$x(n!q.V!V#j#n$Z$[$]$}%c%d%k%o&u&}'O'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-z`!p^$l$t$u$v$w$x(n!o.W!V#j#n$Z$[$]$}%c%d%k%o&u'O'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-z^!q^$l$u$v$w$x(n!m.X!V#j#n$Z$[$]$}%c%d%k%o&u'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-z[!r^$l$v$w$x(n!k.Y!V#j#n$Z$[$]$}%c%d%k%o&u'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zY!s^$l$w$x(n!i.Z!V#j#n$Z$[$]$}%c%d%k%o&u'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zW!t^$l$x(n!g.[!V#j#n$Z$[$]$}%c%d%k%o&u'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zU!u^$l(n!e.]!V#j#n$Z$[$]$}%c%d%k%o&u'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zR$|!vt!x^!`#p#r$l$n$o$p$q$r$s$t$u$v$w$x&R(n#T$b!V#j#n$Z$[$]$d$e$f$}%c%d%k%o&u&x&y&z&{&|&}'O'P'Q'R'S'U'W'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zQ%Q!wV)z'^){+{X%P!w'^){+{T%U!x$b#y!z^!V!`#j#n#p#r$Z$[$]$d$e$f$l$n$o$p$q$r$s$t$u$v$w$x$}%c%d%k%o&R&u&x&y&z&{&|&}'O'P'Q'R'S'U'W'a(n)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-z#y!}^!V!`#j#n#p#r$Z$[$]$d$e$f$l$n$o$p$q$r$s$t$u$v$w$x$}%c%d%k%o&R&u&x&y&z&{&|&}'O'P'Q'R'S'U'W'a(n)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zQ%i!|R't%gS%f!|%g])W&^)X+h-g-w-{Q(v&UQ+Q(wR-^,hWeOf#e%TQ)Z&^Q)d&cQ+b)XR+j)bibOcf#e%T&^&c&g)V)X)b)gR#YaQ#yrQ%r#[Q&]#{Q(P%sQ(R%uR*`(QQ&[#yQ&b#}Q&f$OQ&i$PQ&k$QQ(O%rQ(U%vQ(X%wQ(Z%xQ(]%yQ)U&]Q*_(PQ*b(RR,S*`Q(z&XV,j+T,k-aQ#}uQ$OvQ$PwQ$QxQ%v#`Q%w#aQ%x#bQ%y#cX(y&X+T,k-aQ&Z#yS'}%r&[Q)T&]S*^(O(PS*a(R)US,R*_*`Q,U*bR-P,SQ(}&YV,n+X,o-cQ)S&ZQ*]'}Q+`)TQ,Q*^Q,T*aQ-O,RQ-Q,UR-n-PQ&a#}Q&e$OS(T%v&bS(W%w&fQ*d(UR*f(XQ&`#}U(S%v&a&bS*c(T(UR,V*dQ)Z&^Q+b)XQ,u+hV-v-g-w-{Q&d$OU(V%w&e&fS*e(W(XR,W*fQ)d&cR+j)bT)a&c)bR+i)aQ&h$PS(Y%x&iR*g(ZQ)i&gR+n)gR#R^Q&T#tR(t&TQ,f*|R-],fQ#V`R%p#VQ!TPR$^!TQ$a!VR&w$aQ)m&mR+t)mQ,]*qR-V,]Q*t(hR,`*tQ(j&OS*w(j*xR*x(kQ'g%XS*S'g+gR+g)_Q$j!]R'[$jQ'_%QR)|'_Q%h!|S'u%h'vR'v%iWcOf#e%TS#Zc)V])V&^&c&g)X)b)gQ-`,iR-r-`Q+U(zR,l+UQ+Y(}R,p+YQ)Y&^S+c)Y+dR+d)ZQ-h,uR-x-hQ)c&cS+k)c+lR+l)dQ)h&gS+o)h+pR+p)iUgO#e%TS#hg#iR#ihQiOQ%{#eR'b%TUhO#e%TR#gfR*}(qW^Of#e%TS!VTUQ!`]U#jk{.iQ#nlS#pnoQ#rpQ$Z}Q$[!QQ$]!RQ$d-|S$e-}.OQ$f.PQ$l!_Q$n!kQ$o!lQ$p!mQ$q!nQ$r!oQ$s!pQ$t!qQ$u!rQ$v!sQ$w!tQ$x!uW$}!w'^){+{Q%c!{S%d!|%gQ%k#RQ%o#TQ&R#qU&u$`&v)uQ&x.RQ&y.SQ&z.TQ&{.UQ&|.VQ&}.WQ'O.XQ'P.YQ'Q.ZQ'R.[Q'S.]Q'U.QQ'W.`Q'a%SQ(n&QQ)o&oQ)q&rQ)v.dQ)x']Q*Y'sQ*j(^Q*l(aQ+x)sQ+z)yQ+}*UQ,b*uQ,x+uQ,y+wQ-R,YQ-W,aQ-k,{Q-s-bQ-u-fR-z-tQ!WTR!YUQ#mkQ$W{R._.iQ$VzQ$X|Q%z#dQ%|#lQ&m$TQ&t$YQ)r&sU+r)l+s,wR+y)tR&n$TR(l&OS(h&O(iS*q(f*nQ,_*sV-T,[-U-oQ*r(fR,Z*nR!^WY%X!y%['d'm.kQ%n#SQ'T.^Q'X$hQ'i%ZQ'k%]Q'n%aQ'x.aQ'y.bQ)_&_Q)k&jQ)p&pU*Q'f*R+fQ*X'oQ*Z.eQ*h([Q*k(_Q+^)RQ,X*iQ,i+SQ,m+WQ,r+_Q,t+aQ-d,qQ-e,sQ-l,}Q-m.gR-q-_Q%_!yQ'j%[Q*P'dQ*W'mR.f.kR%R!wR%j!|`dOf#e%T&^&c)X)bT)f&g)gR({&XR)O&YR)[&^R)e&cR,v+hR)j&g",
  nodeNames: "\u26A0 { { < ( FormatSpec None LineComment DocComment Program ImportDeclaration import pkg ImportPath Namespace . } { ImportList ImportName as , c String Escape Interpolation { Integer Float Char CString Escape Boolean true false null self VariableName TypeName ConstName ) ( ParenthesizedExpression ] [ ListExpression IfExpression if LetCondition const VariableDefinition ConstDefinition TupleBinding Block else MatchExpression match MatchBody MatchArm BindingPattern mut VariantPattern PatternArgs LiteralPattern ArithOp TuplePattern => ClosureExpression async ClosureParams ClosureParam : TypeName QualifiedType GenericType > < TypeArgs ? OptionalType ArrayType ; TupleType FunctionType fn PointerType HandleType shared weak AnyType any void UnaryExpression LogicOp ! BitOp BitOp HandleExpression AwaitExpression await BinaryExpression ArithOp ArithOp BitOp BitOp BitOp RangeOp CompareOp LogicOp LogicOp LogicOp CastExpression MemberExpression PropertyName TupleIndex DerefOp CallExpression ArgList Argument ArgumentName Block GenericExpression TypeArgs IndexExpression StructLiteral StructLiteralBody Entry FieldName TryExpression UnwrapExpression link ImportAlias FunctionDeclaration Attribute @ AttributeName pub unsafe FunctionName TypeParams TypeParam TypeDefinition ParamList Param own ReturnType ExternDeclaration extern StructDeclaration struct Implements implements StructBody FieldDeclaration EnumDeclaration enum EnumBody Variant VariantName VariantFields InterfaceDeclaration interface InterfaceBody FunctionSignature TypeAlias type TestDeclaration test VariableDeclaration var WhileStatement while ForStatement for in ReturnStatement return BreakStatement break ContinueStatement continue AssertStatement assert DeferStatement defer UnsafeBlock AssignStatement AssignOp ExpressionStatement",
  maxTerm: 283,
  context: trackContext,
  nodeProps: [
    ["openedBy", 16, "{", 40, "(", 43, "[", 75, "<"],
    ["closedBy", 17, "}", 41, ")", 44, "]", 76, ">"]
  ],
  skippedNodes: [0, 7, 8],
  repeatNodeCount: 22,
  tokenData: "2{~RvXY#iYZ#w]^#ipq#iqr#|rs$Zuv$`vw$mwx%Sxy']yz'bz{'g{|'||}(c}!O(h!O!P(}!P!Q)d!Q!R+_!R![-Y![!].j!]!^.o!^!_.t!_!`/c!`!a/x!a!b/}!b!c0[!c!}0a!}#O0r#P#Q0w#Q#R0|#R#S1Z#T#V1Z#V#W1l#W#o1Z#o#p2V#p#q2[#q#r2q#r#s2v~#nR%t~XY#i]^#ipq#i~#|O%u~~$RP#Q~!_!`$U~$ZO&n~~$`O%{~~$eP&d~!_!`$h~$mO'R~~$rQ&b~vw$x!_!`$}~$}O&p~~%SO'S~~%VVOY%lZw%lx#O%l#O#P%w#P;'S%l;'S;=`'V<%lO%l~%oPwx%r~%wOm~~%zUOY%lZ#i%l#i#j&^#j;'S%l;'S;=`'V<%lO%l~&aQwx%r#o#p&g~&jVOY&gZw&gx#q&g#q#r%l#r;'S&g;'S;=`'P<%lO&g~'SP;=`<%l&g~'YP;=`<%l%l~'bOy~~'gOx~~'lQ&`~uv'r!_!`'w~'wO&e~~'|O'P~~(RQ&f~uv(X!_!`(^~(^O&g~~(cO&}~~(hOe~~(mQ&Z~uv(s!_!`(x~(xO&h~~(}O'O~~)SP_~!O!P)V~)[P&k~!_!`)_~)dO&l~~)iQ&c~!P!Q)o!_!`+Y~)tUV~OY*WZ!P*W!P!Q*o!Q;'S*W;'S;=`*i<%lO*W~*]SV~OY*WZ;'S*W;'S;=`*i<%lO*W~*lP;=`<%l*W~*vSW~V~OY*oZ;'S*o;'S;=`+S<%lO*o~+VP;=`<%l*o~+_O'Q~~+dZk~!O!P,V!Q![-Y!d!e-n!g!h,n!q!r-|!z!{.X#R#S-Y#U#V-n#X#Y,n#c#d-|#l#m.X~,YP!Q![,]~,bSl~!Q![,]!g!h,n#R#S,]#X#Y,n~,qR{|,z}!O,z!Q![-Q~,}P!Q![-Q~-VPl~!Q![-Q~-_Tk~!O!P,V!Q![-Y!g!h,n#R#S-Y#X#Y,n~-sRk~!Q!R-n!R!S-n#R#S-n~.RQk~!Q!Y-|#R#S-|~.^Sk~!Q![.X!c!i.X#R#S.X#T#Z.X~.oO!i~~.tO!s~~.yQ!n~!^!_/P!_!`/^~/UP&i~!_!`/X~/^O'V~~/cO&o~~/hQ&VW!_!`/n!`!a/s~/sO&m~S/xO!dS~/}O!m~~0SP!p~!a!b0V~0[O&r~~0aO#z~~0fS%z~!Q![0a!c!}0a#R#S0a#T#o0a~0wO|~~0|O{~~1RP&j~!_!`1U~1ZO'U~~1`S%x~!Q![1Z!c!}1Z#R#S1Z#T#o1Z~1qT%x~rs2Q!Q![1Z!c!}1Z#R#S1Z#T#o1Z~2VO&O~~2[Oa~~2aQ&[~!_!`2g#p#q2l~2lO'T~~2qO&q~~2vO`~~2{O&a~",
  tokenizers: [uniTokens, 2, 3, new import_lr2.LocalTokenGroup("#P~RRrs[#O#Pa#o#p!y~aO&u~~dUOYvZ#iv#i#j{#j;'Sv;'S;=`!s<%lOv~{Oh~~!QPh~#o#p!T~!WVOY!TZr!Ts#q!T#q#rv#r;'S!T;'S;=`!m<%lO!T~!pP;=`<%l!T~!vP;=`<%lv~#OOj~~", 92, 228), new import_lr2.LocalTokenGroup("y~RQrsX#O#P^~^O&Q~~aSOYmZ;'Sm;'S;=`r<%lOm~rOo~~uP;=`<%lm~", 40, 231)],
  topRules: { "Program": [0, 9] },
  specialized: [{ term: 226, get: (value, stack) => specializeCap(value, stack) << 1, external: specializeCap }, { term: 224, get: (value) => spec_identifier[value] || -1 }],
  tokenPrec: 7664
});

// src/highlight.js
var import_highlight = require("@lezer/highlight");
var uniHighlighting = (0, import_highlight.styleTags)({
  "if else match while for in break continue return await defer": import_highlight.tags.controlKeyword,
  "fn struct enum interface type const var test extern": import_highlight.tags.definitionKeyword,
  "import pkg c link": import_highlight.tags.moduleKeyword,
  "pub mut own shared weak unsafe async any implements": import_highlight.tags.modifier,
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
