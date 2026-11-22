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
var newline = 213;
var fieldName = 214;
var memberKw = 215;
var structBrace = 1;
var blockBrace = 2;
var genericOpen = 3;
var closureOpen = 4;
var FormatSpec = 5;
var shiftRight = 216;
var greaterEqual = 217;
var shiftRightAssign = 218;
var constIdent = 219;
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
var _while = 172;
var _for = 174;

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
var spec_identifier = { __proto__: null, import: 22, pkg: 25, as: 40, c: 45, true: 66, false: 68, null: 70, self: 72, if: 94, const: 98, else: 108, match: 112, mut: 120, async: 136, fn: 168, shared: 174, weak: 176, any: 180, void: 182, await: 198, link: 261, pub: 272, export: 274, unsafe: 276, own: 290, extern: 296, struct: 300, implements: 304, enum: 312, interface: 324, type: 332, test: 336, var: 340, while: 344, for: 348, in: 350, return: 354, break: 358, continue: 362, assert: 366, defer: 370 };
var parser = import_lr2.LRParser.deserialize({
  version: 14,
  states: "!EQO$hQROOO$oO`O'#CzOOQP'#DR'#DROOQP'#DS'#DSOOQP'#DT'#DTO&nQRO'#DWO&uQRO'#DZOOQP'#Dn'#DnO&|QQO'#DsO'UQQO'#DqOOQP'#E]'#E]OOQP'#E_'#E_OOQP'#E`'#E`O'ZQRO'#E[O+TQTO'#GaOOQP'#H['#H[O,TOWO'#CsO,cQRO'#FVOOQO'#Go'#GoO-SQQO'#ITO-mQQO'#FUOOQP'#HU'#HUO0wQRO'#GwO1UQRO'#HTO1UQRO'#HTQOQQOOOOQP'#C|'#C|O1aQRO'#D[O$zQRO'#DeO1hQRO'#DqO1pQRO'#EaO'ZQRO'#EaO'ZQRO'#EbO1wQQO'#CfO2SQRO'#ITO2[QQO'#G^O2gQQO'#FeO2lQQO'#FgO2lQQO'#FmO2lQQO'#FsO2lQQO'#FwO2zQQO'#FyO3PQQO'#F{O1aQRO'#F}O3_QQO'#GPO3pQRO'#GSOOQP'#GU'#GUOOQP'#GW'#GWO$zQRO'#GYO$zQRO'#G[OOOO'#Ge'#GeO3}O`O,59fOOQP,59f,59fO6`QRO'#H`O6mQQO,59rO6rQRO'#DqO6wQQO,59uOOQO'#D`'#D`O6|QQO'#DtO7XQQO'#HjO7aQQO,5:_O7fQRO,5:]O9|QTO,5:vOOQP'#Ee'#EeOOQP'#Ef'#EfOOQP'#Eg'#EgOOQP'#Eh'#EhOOQP'#Ei'#EiOOQP'#Ej'#EjOOQP'#Ek'#EkOOQP'#El'#ElOOQP'#Em'#EmOOQP'#En'#EnO'ZQRO,5;OO'ZQRO,5;OO'ZQRO,5;OO'ZQRO,5;OO'ZQRO,5;OO'ZQRO,5;OO'ZQRO,5;OO'ZQRO,5;OO'ZQRO,5;OO'ZQRO,5;OO'ZQRO,5;OO:sQRO,5;[O;[QRO'#EuO={QTO,5;`O>rQQO'#EzOOQP,5;e,5;eO$zQRO,5;gO?mQRO'#E}OOQP,5;h,5;hOOQP,5;l,5;lOOQP,5;m,5;mOOQP'#G`'#G`O$zQRO,5<yO?}QQO,5;ZO$zQRO'#CuOOOO'#Gd'#GdO@uOWO,59_OOQP,59_,59_OOQO'#FX'#FXOOQO,5;q,5;qOOQO-E:m-E:mO2SQRO,5>oOATQQO,5>oOAYQQO,5>oOAbQQO,5<PO2lQQO,5<RO2lQQO,5<XO2lQQO,5<_O2lQQO,5<cO3PQQO,5<gOAgQRO'#DcOOQP,5;p,5;pOOQP,5=c,5=cOOQP-E:u-E:uOAnQRO,5=oOAyQRO'#HaOOQO'#Ha'#HaO3PQQO'#D^O-mQQO,59vOBQQRO,5:POBXQQO,5:]ODmQTO,5:{O'ZQRO,5:{OGsQTO,5:|OOQP'#Cj'#CjOHjQRO'#CiOH{QRO,59QO1}QQO,59QO2zQQO,59QOOQO'#F]'#F]OIZQQO,5>oOOQP,5<x,5<xO2SQRO,5<POOQO'#F`'#F`OIcQQO,5<ROInQQO,5<XOIyQQO,5<_OJRQSO,5<cO-mQQO,5<eOOQO'#Da'#DaOJZQQO'#DbOOQO'#Hb'#HbOJlQSO,5<gO-mQQO,5<iOJtQQO,5<kO3PQQO,5<kOJ|QRO,5<nOKZQRO,5<tOKhQRO,5<vOOOO-E:c-E:cOOQP1G/Q1G/QOKuQRO,5=zOLPQQO,5=zOL[QRO,5;`OOQP1G/^1G/^OLrQRO,5:vOMYQRO,5:{OMpQRO,5:|OOQP1G/a1G/aONWQQO,5:`O! OQQO,5>UO! WQQO,5>UOOQO1G/y1G/yO! `QTO1G/wOOQP1G/w1G/wO!%UQTO1G0jO!%fQTO1G0jO!(rQTO1G0jO!(|QTO1G0jO!,VQTO1G0jO!,^QTO1G0jO!/aQTO1G0jO!/kQTO1G0jO!2tQTO1G0jO!2{QTO1G0jO!5`QTO1G0jOOQP'#Eq'#EqOOQP'#Er'#ErOOQP'#Es'#EsOOQP1G0v1G0vO!6YQRO'#EvOOQO'#Ew'#EwO!6dQQO'#EvO!6iQQO'#IQO!6qQQO,5;aO$zQRO'#EvOAgQRO'#ExOOQP1G0z1G0zOOQP'#Dv'#DvO!9iQRO'#HkO!9pQQO'#HlO!:OQRO'#HkONWQQO'#EOO!:VQQO'#EQONWQQO'#ETOOQP'#Hk'#HkO!:^QQO,5;fO!:cQQO'#ERO!:hQQO'#EUO!:oQQO'#EXO!:}QRO1G1RO!;UQRO'#FOOOQO'#FP'#FPO!;fQQO'#FOO!;kQRO'#GnO!;{QRO'#IRO!;{QRO'#IRO!<WQQO,5;iO!<]QRO1G2eO!?oQTO'#HkO!?vQTO'#HkO!B^QTO1G0uO!CTQRO,59aOOOO-E:b-E:bOOQP1G.y1G.yOIZQQO1G4ZO2SQRO1G4ZO!C_QQO1G4ZO2SQRO1G1kOIcQQO1G1mOInQQO1G1sOIyQQO1G1yO!CdQSO1G1}O!ClQSO1G2RO!CtQQO,59}O!CyQSO,59xO!F_QTO1G/bO!HVQRO'#DgOOQP1G/k1G/kO7fQRO1G/wO!JsQTO1G0gO!KjQQO,59TO!KrQRO,59TO!LTQQO1G.lO!L`QRO1G.lO!LnQRO1G.lO!MPQQO'#F^O!MbQQO'#FaO!MsQRO1G4ZO!NUQQO1G4ZOIZQQO1G1kO!NrQRO'#FkONWQQO'#FiOOQP1G1m1G1mO# PQQO1G1mO# UQQO1G1mO# {QRO'#FoOOQP1G1s1G1sO#!YQQO1G1sO#!_QQO1G1sO#!{QRO'#FuOOQP1G1y1G1yO##YQQO1G1yONWQQO1G1}O!CgQSO1G1}OOQP1G2P1G2PO##_QQO'#HcO##gQQO,59|O$zQRO1G2RO?}QQO1G2ROOQP1G2T1G2TO$zQRO1G2VO3PQQO1G2VO##lQQO1G2VO##tQRO,5=QO#$RQRO1G3fOOQO-E:d-E:dO#&rQRO1G0jO#'SQRO1G0jO#*PQRO1G0jO#*ZQRO1G0jO#-TQRO1G0jO#-[QRO1G0jO#0OQRO1G0jO#0YQRO1G0jO#3SQRO1G0jO#3ZQRO1G0jO#3bQRO1G0jO#3{QRO1G0uO#4cQRO1G/wO#5SQRO1G/bO#5mQRO1G0gO#6TQQO1G/zOOQO,5=W,5=WO#6`QQO1G3pOOQO-E:j-E:jO#6hQRO,5;bO#6oQRO,5>lO#6|QQO,5>lOOQP1G0{1G0{O#7UQRO,5;bO#7`QQO,5;dO!:oQQO,5:cO>rQQO'#D{OOQP,5:d,5:dO#7eQQO,5>WO#7oQQO,5>WOOQP,5:i,5:iO#7zQQO,5:jO#8VQQO,5:lO#:qQRO,5:oOOQP1G1Q1G1QO!:VQQO,5:mO#=kQRO,5:pONWQQO,5:pO#@eQRO,5:sOOQP,5:s,5:sOOQP7+&m7+&mO$zQRO,5;jOOQP,5=Y,5=YOOQP-E:l-E:lO#@xQRO,5>mOOQP1G1T1G1TO#ATQTO,5:oO#AzQTO,5:pO#BqQTO,5:sOOOO1G.{1G.{O#ChQQO1G.{O#CmQRO7+)uO!NUQQO7+)uOIZQQO7+)uO2SQRO7+)uOIZQQO7+'VOOQP7+'X7+'XO# PQQO7+'XO# UQQO7+'XOOQP7+'_7+'_O#!YQQO7+'_O#!_QQO7+'_OOQP7+'e7+'eO##YQQO7+'eONWQQO7+'iO#DOQSO7+'iO$zQRO7+'mO?}QQO7+'mOOQP1G/i1G/iO$zQRO1G/dO#DTQQO7+$|O#D]QQO'#DkOOQO'#Dm'#DmO#DnQQO'#DmO#DvQQO'#DoOOQO'#Hf'#HfO#D}QQO'#DhO#EVQRO'#GjO#EdQRO'#HeO#EdQRO'#HeO#EoQQO,5:RO#EtQQO'#DiO#EyQTO7+%cOOQP7+%c7+%cOOQP,5<|,5<|O#FyQQO'#CnOOQP1G.o1G.oO!KjQQO1G.oOOQP-E:`-E:`OOQP'#FT'#FTOOQP7+$W7+$WO!LTQQO7+$WO2zQQO7+$WO#GXQQO'#F_O#GdQQO'#IUO#GlQQO,5;xO#GqQQO'#FbO#GvQQO'#IVO#HOQQO,5;{OOQO'#Fb'#FbO#HTQQO'#FbO#H]QQO'#FdOOQP7+)u7+)uO#HdQRO7+'VO!NUQQO7+'VO,nQQO'#ITO#HrQQO'#FlO#HwQRO'#GsO#IUQRO'#IWO#IUQRO'#IWO#IaQQO,5<VO1kQQO'#ITO2_QQO'#ITO#IfQQO,5<TOOQP'#Fq'#FqO#IqQRO'#FpO#JPQRO'#GuO#J^QRO'#IXO#J^QRO'#IXO#JiQQO,5<ZOOQP'#Fv'#FvO#JnQRO'#GvO#J{QRO'#IZO#J{QRO'#IZO#KWQQO,5<aO#K]QRO7+'iO#KkQQO,5=}O#K|QQO,5=}OOQO1G/h1G/hO#LUQRO7+'mO#LcQSO7+'mO#LkQRO7+'qO#LrQQO7+'qO$zQRO7+'qO3PQQO7+'qP$zQRO'#GfO#LwQRO7+%cP#EtQQO'#GlO#MhQRO1G0|O$zQRO1G0|OOQO,5=X,5=XO#MrQRO1G4WOOQO-E:k-E:kOOQP1G1O1G1OOOQP1G/}1G/}O#NPQQO,5:gO#NUQQO,5=VO#NgQQO1G3rOOQO-E:i-E:iOOQP1G0U1G0UO$zQRO1G0UOOQP1G0W1G0WO#NqQQO1G0XO$#]QRO1G0[O$#pQRO1G1UO$#}QTO1G0[OOOO7+$g7+$gOOQP<<Ma<<MaO$$tQRO<<MaO!NUQQO<<MaOIZQQO<<MaO$%VQRO<<JqO!NUQQO<<JqOOQP<<Js<<JsO# PQQO<<JsOOQP<<Jy<<JyO#!YQQO<<JyOOQP<<KP<<KPO$%eQRO<<KTONWQQO<<KTO$%sQRO<<KXO$&QQSO<<KXO$&YQRO7+%OOOQP<<Hh<<HhO#DvQQO'#DlOOQO,5:V,5:VOOQO,5:X,5:XO$&aQQO'#HgO$&iQQO,5:ZO!GXQQO'#GiO$&nQQO,5:SO$&vQRO,5:SOOQP,5=U,5=UOOQP-E:h-E:hO$&}QRO,5>POOQP1G/m1G/mOOQO,5:T,5:TO$'YQQO'#CoO$'eQQO'#HWO$'mQQO,59YOOQP7+$Z7+$ZP1}QQO'#GbOOQP<<Gr<<GrO$'rQRO<<GrONWQQO,5;yO$(QQQO,5>pO$(cQQO,5>pOOQO1G1d1G1dO?}QQO,5;|O$(kQQO,5>qO$(|QQO,5>qOOQP1G1g1G1gOOQO,5;|,5;|O$)UQQO,5;|O$)ZQRO,5<OO$)oQQO,5<OOOQP<<Jq<<JqO?}QQO,5<WOOQP,5=_,5=_OOQP-E:q-E:qO$)vQRO,5>rOOQP1G1q1G1qONWQQO'#GkO$*RQQO1G1oO$*ZQRO'#FrOOQP,5<[,5<[OOQP,5=a,5=aOOQP-E:s-E:sO$*cQRO,5>sOOQP1G1u1G1uOOQP,5=b,5=bOOQP-E:t-E:tO$*nQRO,5>uOOQP1G1{1G1{OOQO,5=R,5=RO$*yQQO1G3iOOQO-E:e-E:eO$zQRO<<KXOOQP<<K]<<K]O$zQRO<<K]O#LkQRO<<K]O$+[QQO<<K]O$+aQRO7+&hP$+kQRO'#GmOOQP1G0R1G0RO$+uQRO7+%pO$.cQRO7+%sO$.vQTO7+%sOOQPANB{ANB{O$/pQROANB{O!NUQQOANB{OOQPAN@]AN@]O$0RQROAN@]OOQPAN@_AN@_OOQPAN@eAN@eO$0aQROAN@oO$zQROAN@sO$0oQQO,5:WO$0tQQO,5>RO$0{QQO,5>ROOQO1G/u1G/uOOQO,5=T,5=TOOQO-E:g-E:gO$&vQRO1G/nO$1TQRO1G/nOOQP1G/n1G/nO$1bQQO,59ZO$1mQQO,5=rO$1{QQO,5=rOOQP1G.t1G.tO!LTQQOAN=^O$2TQQO1G1eOOQO,5=],5=]O$2cQQO1G4[OOQO-E:o-E:oO$2tQSO1G1hOOQO,5=^,5=^O$3SQQO1G4]OOQO-E:p-E:pO?}QQO1G1hO$3eQRO1G1jONWQQO1G1jO$3yQTO1G1rO$4_QQO'#IYO$4gQQO,5<^P3PQQO'#GgO$4lQROAN@sO#LkQROAN@wOOQPAN@wAN@wO$zQROAN@wOOQP<<I[<<I[ONWQQO<<I_OOQPG28gG28gO$4yQROG28gOOQPG25wG25wO$5[QROG26_OOQO1G/r1G/rOOQO,5=S,5=SO$5iQQO1G3mOOQO-E:f-E:fO$5pQRO7+%YOOQP7+%Y7+%YOOQO1G.u1G.uOOQO,5<},5<}O$5}QQO1G3^OOQO-E:a-E:aOOQPG22xG22xONWQQO'#GpO$6]QQO7+'PP2lQQO'#GqO$zQRO7+'SP$6hQQO'#GrO$6vQSO7+'SO$7UQRO7+'UO$zQRO7+'^O$7jQRO,5>tO$7rQQO,5>tOOQP1G1x1G1xOOQPG26cG26cO#LkQROG26cO$:aQROAN>yO$:tQTOAN>yOOQPLD.RLD.RP!GXQQO'#GhP$;kQQO'#GcO$;vQQO,5=[OOQO-E:n-E:nO$<UQRO<<JnO$zQRO<<JnO$<`QRO<<JxOOQO,5=`,5=`O$<pQRO1G4`OOQO-E:r-E:rOOQPLD+}LD+}O$<xQROAN@YP!NmQRO'#GtO$zQRO'#E[O$=SQRO'#EaO$zQRO'#EaO$zQRO'#EbO$&vQRO,5:]O$zQRO,5;OO$zQRO,5;OO$zQRO,5;OO$zQRO,5;OO$zQRO,5;OO$zQRO,5;OO$zQRO,5;OO$zQRO,5;OO$zQRO,5;OO$zQRO,5;OO$zQRO,5;OONWQQO,5;ZO-mQQO,59vO$zQRO,5:{O?}QQO'#ETO$=ZQQO'#EUO!:oQQO'#EXO$&vQRO1G/wO?}QQO,5:pO$=bQQO1G0XO?}QQO<<I_O$=gQQO'#DqO1aQRO'#D[O$=lQQO,5:]O!:VQQO,5:mO$=qQQO7+$|O6rQRO'#DqO$=yQQO'#ER",
  stateData: "$>Z~O%uOS%vOSVOSWOS~OSWOU_OZqOk_Ol_Om_OqjOrjOs_Ot_OyTO|UO!PkO!RzO!YlO!fmO!vrO!ynO!zoO#QYO#VpO#zaO#|bO#}bO$OsO$YtO$[uO$bvO$hwO$lxO$nyO$pzO$r{O$t|O$w}O$y!OO${!PO$}!QO%P!RO%mfO%sSO%yQO%{RO%|`O&PPO&[VO&bZO&c[O~O%l%wP~P`Oo!SO&Q!SO&R!UO~OSWOU_Ok_Ol_Om_OqjOrjOs_Ot_OyTO|UO!P.iO!YlO!f!XO!y-}O!z.OO#QYO#V.PO%sSO%yQO%{RO%|`O&PPO&[VO&bZO&c[O~Ox&SP~P$zO{&SP~P$zO%y!ZOx&^P~O!d!_O~OSWOU_Ok_Ol_Om_OqjOrjOs_Ot_OyTO|UO!PkO!YlO!f.mO!ynO!zoO#QYO#VpO%sSO%yQO%{RO%|`O&PPO&[VO&bZO&c[O~OP!|OR!yO_!vOd#SOy!wO|!{O!m!gO!n!gO!p#OO#Q#PO%p!cO%q!gO&[!bO&]!eO&a!aO&c[O&d!aO&e!aO&f!aO&g!bO&h!bO&i!bO&j!cO&k!dO&l!fO&m!fO&n!gO&o!gO&p!gO&q!hO&r!iO&s!jO~O%r#QO&W#QO'O#QO'P#QO'Q#QO'R#QO'S#QO'T#QO'U#QO'V#QO'W#QO%l%TX%m%TX`%TX~P(}Oh#UOj#TO%}#UO&v#WO~O%o#XO%y#XO%{#XO~O!f#]O!v#[O#zaO#|bO#}bO$O#^O~O!R#dO$Y#_O$[#`O$b#aO$h#bO$l#cO$p#dO~P,nOa#eO~OSWOU_OZqOk_Ol_Om_OqjOrjOs_Ot_OyTO|UO!PkO!RzO!YlO!fmO!vrO!ynO!zoO#QYO#VpO#zaO#|bO#}bO$OsO$YtO$[uO$bvO$hwO$lxO$nyO$pzO$r{O$t|O$w}O$y!OO${!PO$}!QO%P!RO%sSO%yQO%{RO%|`O&PPO&[VO&bZO&c[O~O%l%kX%m%kX`%kX~P-rO%mfO%l%wX`%wX~O!R#lO~P$zOSWO!v#[O~O!^#qO~P'ZO[#vOf#wO%y#sO~O%o#xO%y#xO~Oa#eO!f#]O!v#[O~O!v#{O~OU#|O%s#|O%y#|O%{#|O~O%|`O~Oy$TO%s$SO%y!ZO%{$SO~Oy$TO!^$YO%s$SO%y!ZO%{$SO~O%l$vX%m$vX`$vX~P$zOo!SO&Q!SO&R$_O~OP!|OR!yO_!vOd.^Oy!wO|!{O!m!gO!n!gO!p#OO#Q#PO%p!cO%q!gO&[!bO&]!eO&a!aO&c[O&d!aO&e!aO&f!aO&g!bO&h!bO&i!bO&j!cO&k!dO&l!fO&m!fO&n!gO&o!gO&p!gO&q!hO&r!iO&s!jO~Oe$`Ox&SX{&SX~P4YOx$cO~OSWO~O{$gO~O!i$hOe!hXx!hX~Oe$iOx&^X~Ox$kO~Oa#eO~P'ZOP!|OR!yO_!vOy!wO|!{O!p#OO#Q#POd#Oa!m#Oa!n#Oa%l#Oa%m#Oa%p#Oa%q#Oa&[#Oa&]#Oa&a#Oa&c#Oa&d#Oa&e#Oa&f#Oa&g#Oa&h#Oa&i#Oa&j#Oa&k#Oa&l#Oa&m#Oa&n#Oa&o#Oa&p#Oa&q#Oa&r#Oa&s#Oa`#Oa~O%r#Oa&W#Oa'O#Oa'P#Oa'Q#Oa'R#Oa'S#Oa'T#Oa'U#Oa'V#Oa'W#Oa~P7mOU$|Ok$zO%o$yO%sSO%y$yO%{RO&a${O~O!^%SO%n%OOx&tP~P$zOQ%TOP#haR#ha_#had#hay#ha|#ha!m#ha!n#ha!p#ha#Q#ha%l#ha%m#ha%p#ha%q#ha&[#ha&]#ha&a#ha&c#ha&d#ha&e#ha&f#ha&g#ha&h#ha&i#ha&j#ha&k#ha&l#ha&m#ha&n#ha&o#ha&p#ha&q#ha&r#ha&s#ha`#ha~O%r#ha&W#ha'O#ha'P#ha'Q#ha'R#ha'S#ha'T#ha'U#ha'V#ha'W#ha~P;iOU%VOy%[O|%ZO!v%`O!y%aO!z%aO!|%bO!}%^O%s%VO%y%VO%{%VO&a%]O!m&`P~Oe%gO%m%gO%n%eO`&uP~P$zOU%VOy%[O|%ZO!v.nO!y.bO!z.bO!|.cO!}%^O%s%VO%y%VO%{%VO&a.aO~Oh#UOj#TO%}#UO&v%qO~O!v%sO~O!f%tO!v%sO~O!v%uO~O`%wP~P`O%mfO%l%wa`%wa~Oa&TX~P4YOa&OO~P4YO!d&QO~OP!|OR!yO_!vOy!wO|!{O!p#OO#Q#POd#Ta!m#Ta!n#Ta%l#Ta%m#Ta%p#Ta%q#Ta&[#Ta&]#Ta&a#Ta&c#Ta&d#Ta&e#Ta&f#Ta&g#Ta&h#Ta&i#Ta&j#Ta&k#Ta&l#Ta&m#Ta&n#Ta&o#Ta&p#Ta&q#Ta&r#Ta&s#Ta`#Ta~O%r#Ta&W#Ta'O#Ta'P#Ta'Q#Ta'R#Ta'S#Ta'T#Ta'U#Ta'V#Ta'W#Ta~PB^OP!|OR!yO_!vOy!wO|!{O!p#OO#Q#POd#Ua!m#Ua!n#Ua%l#Ua%m#Ua%p#Ua%q#Ua&[#Ua&]#Ua&a#Ua&c#Ua&d#Ua&e#Ua&f#Ua&g#Ua&h#Ua&i#Ua&j#Ua&k#Ua&l#Ua&m#Ua&n#Ua&o#Ua&p#Ua&q#Ua&r#Ua&s#Ua`#Ua~O%r#Ua&W#Ua'O#Ua'P#Ua'Q#Ua'R#Ua'S#Ua'T#Ua'U#Ua'V#Ua'W#Ua~PEdO_&SOd]X%l]X%m]X`]X~Od&UO%lYa%mYa`Ya~Oy&YO!n&XO~Oa&^O!n&XO$^&_O~Oa&cO!n&XO$^&_O~Oa&gO!n&XO~O!n&XO&W&jO~Oy$TO%s$SO%y!ZO%{$SOx&VP~O!i&pO&W&oO~Oe&sO$u&rO~O%l$va%m$va`$va~P4YO%l$|a%m$|a`$|a~P4YO%l%Oa%m%Oa`%Oa~P4YOx&Sa{&Sa~P$zOe&vOx&Sa{&Sa~Oe#hax#ha{#haa#ha!i#haT#ha~P;iOe#Oax#Oa{#Oaa#Oa!i#OaT#Oa~P7mOe#Tax#Ta{#Taa#Ta!i#TaT#Ta~PB^Oe#Uax#Ua{#Uaa#Ua!i#UaT#Ua~PEdOU%VOy%[O|%ZO!v%`O!y%aO!z%aO!|%bO!}%^O%s%VO%y%VO%{%VO&a%]O~O%y!ZOx&^a~Oe'ZOx&^a~O%l!ei%m!ei%r!ei&W!ei'O!ei'P!ei'Q!ei'R!ei'S!ei'T!ei'U!ei'V!ei'W!ei`!ei~P(}OP!|OR!yO_!vOd#SOy!wO|!{O!p#OO#Q#PO!m#Wi!n#Wi%l#Wi%m#Wi%p#Wi%q#Wi%r#Wi&W#Wi&[#Wi&]#Wi&c#Wi&g#Wi&h#Wi&i#Wi&j#Wi&k#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&s#Wi'O#Wi'P#Wi'Q#Wi'R#Wi'S#Wi'T#Wi'U#Wi'V#Wi'W#Wi`#Wi~O&a#Wi&d#Wi&e#Wi&f#Wi~P!!`O&a!aO&d!aO&e!aO&f!aO~P!!`OP!|OR!yO_!vOd#SOy!wO|!{O!p#OO#Q#PO&[!bO&a!aO&d!aO&e!aO&f!aO&g!bO&h!bO&i!bO!m#Wi!n#Wi%l#Wi%m#Wi%q#Wi%r#Wi&W#Wi&]#Wi&c#Wi&k#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&s#Wi'O#Wi'P#Wi'Q#Wi'R#Wi'S#Wi'T#Wi'U#Wi'V#Wi'W#Wi`#Wi~O%p#Wi&j#Wi~P!%vO%p!cO&j!cO~P!%vOP!|OR!yO_!vOd#SOy!wO|!{O!p#OO#Q#PO%p!cO&[!bO&a!aO&c[O&d!aO&e!aO&f!aO&g!bO&h!bO&i!bO&j!cO!m#Wi!n#Wi%l#Wi%m#Wi%q#Wi%r#Wi&W#Wi&]#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&s#Wi'O#Wi'P#Wi'Q#Wi'R#Wi'S#Wi'T#Wi'U#Wi'V#Wi'W#Wi`#Wi~O&k#Wi~P!)WO&k!dO~P!)WOP!|OR!yO_!vOd#SOy!wO|!{O!p#OO#Q#PO%p!cO&[!bO&]!eO&a!aO&c[O&d!aO&e!aO&f!aO&g!bO&h!bO&i!bO&j!cO&k!dO!m#Wi!n#Wi%l#Wi%m#Wi%q#Wi%r#Wi&W#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&s#Wi'O#Wi'P#Wi'Q#Wi'R#Wi'S#Wi'T#Wi'U#Wi'V#Wi'W#Wi`#Wi~O&l#Wi&m#Wi~P!,eO&l!fO&m!fO~P!,eOP!|OR!yO_!vOd#SOy!wO|!{O!m!gO!n!gO!p#OO#Q#PO%p!cO%q!gO&[!bO&]!eO&a!aO&c[O&d!aO&e!aO&f!aO&g!bO&h!bO&i!bO&j!cO&k!dO&l!fO&m!fO&n!gO&o!gO&p!gO%l#Wi%m#Wi%r#Wi&W#Wi&r#Wi&s#Wi'O#Wi'P#Wi'Q#Wi'R#Wi'S#Wi'T#Wi'U#Wi'V#Wi'W#Wi`#Wi~O&q#Wi~P!/uO&q!hO~P!/uOP!|OR!yO_!vOy!wO|!{O!m!gO!n!gO!p#OO#Q#PO%p!cO%q!gO&[!bO&]!eO&a!aO&c[O&d!aO&e!aO&f!aO&g!bO&h!bO&i!bO&j!cO&k!dO&l!fO&m!fO&n!gO&o!gO&p!gO&q!hO&r!iO%l#Wi%m#Wi&s#Wi`#Wi~Od#SO%r#Wi&W#Wi'O#Wi'P#Wi'Q#Wi'R#Wi'S#Wi'T#Wi'U#Wi'V#Wi'W#Wi~P!3SOe#jXx#jX~P4YO!i']O~Oe'^Ox&tX~Ox'`O~O!n'dOe&_X!m&_X!p&_XP&_XR&_Xd&_Xx&_Xy&_X|&_X#Q&_X%p&_X%q&_X&[&_X&]&_X&a&_X&c&_X&d&_X&e&_X&f&_X&g&_X&h&_X&i&_X&j&_X&k&_X&l&_X&m&_X&n&_X&o&_X&p&_X&q&_X&r&_X&s&_X{&_X!s&_Xa&_X%l&_X%m&_X`&_X!i&_XT&_X~O_'cO~P!6vOe'fO!p'hO!m&`Xx&`X~O_&_X~P!6vOx&`P~PNWO!m'lO~Oy'mO~O!^'oO~PNWOU%VO%s%VO%y%VO%{%VO~O{'rO~P4YO!i'sO`#rXe#rX%m#rX~P4YO!i'sO~O%n%eO`%bXe%bX%m%bX~P$zOe%gO%m%gO`&uX~O`'wO~O%l%Ri%m%Ri`%Ri~P4YO!n'dOP&_XR&_Xd&_Xy&_X|&_X!m&_X!p&_X#Q&_X%l&_X%m&_X%p&_X%q&_X%r&_X&W&_X&[&_X&]&_X&a&_X&c&_X&d&_X&e&_X&f&_X&g&_X&h&_X&i&_X&j&_X&k&_X&l&_X&m&_X&n&_X&o&_X&p&_X&q&_X&r&_X&s&_X'O&_X'P&_X'Q&_X'R&_X'S&_X'T&_X'U&_X'V&_X'W&_X`&_Xe&_Xx&_X~O_'cO~P!<jO_&_X~P!<jO!p'hOP#ciR#ci_#cid#ciy#ci|#ci!m#ci!n#ci#Q#ci%l#ci%m#ci%p#ci%q#ci&[#ci&]#ci&a#ci&c#ci&d#ci&e#ci&f#ci&g#ci&h#ci&i#ci&j#ci&k#ci&l#ci&m#ci&n#ci&o#ci&p#ci&q#ci&r#ci&s#ci`#ci~O%r#ci&W#ci'O#ci'P#ci'Q#ci'R#ci'S#ci'T#ci'U#ci'V#ci'W#ci~P!?}OT'|O`'{O~P4YO!v(QO~O!n&XO&W([O~O!i(_O&W(^O~O`(`O~O&W(aO~OP!OiR!Oi_!Oid!Oiy!Oi|!Oi!m!Oi!n!Oi!p!Oi#Q!Oi%l!Oi%m!Oi%p!Oi%q!Oi&[!Oi&]!Oi&a!Oi&c!Oi&d!Oi&e!Oi&f!Oi&g!Oi&h!Oi&i!Oi&j!Oi&k!Oi&l!Oi&m!Oi&n!Oi&o!Oi&p!Oi&q!Oi&r!Oi&s!Oi`!Oi~O!W(bO%r!Oi&W!Oi'O!Oi'P!Oi'Q!Oi'R!Oi'S!Oi'T!Oi'U!Oi'V!Oi'W!Oi~P!DOOU(cOk(dOl(dOm(dOqjOrjOs(dOy(fO!^(mO%sSO%y!ZO%{RO%|`O&[VO~Oe(iO%m(iO`&XP~P!GXOP!|OR!yO_!vOy!wO|!{O!p#OO#Q#POd#Ti!m#Ti!n#Ti%l#Ti%m#Ti%p#Ti%q#Ti&[#Ti&]#Ti&a#Ti&c#Ti&d#Ti&e#Ti&f#Ti&g#Ti&h#Ti&i#Ti&j#Ti&k#Ti&l#Ti&m#Ti&n#Ti&o#Ti&p#Ti&q#Ti&r#Ti&s#Ti`#Ti~O%r#Ti&W#Ti'O#Ti'P#Ti'Q#Ti'R#Ti'S#Ti'T#Ti'U#Ti'V#Ti'W#Ti~P!HdOa(qO%y#sO~O_(sOd]a%l]a%m]a`]a~O%s(uO%y(uO%{(uO~Od(wO%lYi%mYi`Yi~Od(wO#v(xO%lYi%mYi`Yi~OU#|O%s#|O%y#|O%{#|O!m&xP~Ot)PO!^)QO$V)QO%y!ZOx&yP~O!i)ROa&wi`&wie&wi%m&wi~Oy&YO~O!f)]O!vrO#zaO#|bO#}bO$O)^O%n%eO~Oe)XO%m)XO`&zP~P!NZOa&^O~Oa&^O$^&_O~OU)`O!f)]O!vrO#zaO#|bO#}bO$O)^O%s)`O%{)`O~Oe)bO%m)bO`&{P~P# ^Oa&cO~Oa&cO$^&_O~O!f)]O!vrO#zaO#|bO#}bO$O)^O~Oe)gO%m)gO`&}P~P#!gOa&gO~Oe)lOx&VX~Ox)nO~Oe)tO$u)sO~Oe%Yax%Ya{%Ya~P4YOx&Si{&Si~P$zOP!|OR!yO_!vOd.^Oy!wO|!{O!p#OO#Q#POe#Wix#Wi!m#Wi!n#Wi%p#Wi%q#Wi&[#Wi&]#Wi&c#Wi&g#Wi&h#Wi&i#Wi&j#Wi&k#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&s#Wi{#Wia#Wi%l#Wi%m#Wi`#Wi!i#WiT#Wi~O&a#Wi&d#Wi&e#Wi&f#Wi~P#$]O&a!aO&d!aO&e!aO&f!aO~P#$]OP!|OR!yO_!vOd.^Oy!wO|!{O!p#OO#Q#PO&[!bO&a!aO&d!aO&e!aO&f!aO&g!bO&h!bO&i!bOe#Wix#Wi!m#Wi!n#Wi%q#Wi&]#Wi&c#Wi&k#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&s#Wi{#Wia#Wi%l#Wi%m#Wi`#Wi!i#WiT#Wi~O%p#Wi&j#Wi~P#'dO%p!cO&j!cO~P#'dOP!|OR!yO_!vOd.^Oy!wO|!{O!p#OO#Q#PO%p!cO&[!bO&a!aO&c[O&d!aO&e!aO&f!aO&g!bO&h!bO&i!bO&j!cOe#Wix#Wi!m#Wi!n#Wi%q#Wi&]#Wi&l#Wi&m#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&s#Wi{#Wia#Wi%l#Wi%m#Wi`#Wi!i#WiT#Wi~O&k#Wi~P#*eO&k!dO~P#*eOP!|OR!yO_!vOd.^Oy!wO|!{O!p#OO#Q#PO%p!cO&[!bO&]!eO&a!aO&c[O&d!aO&e!aO&f!aO&g!bO&h!bO&i!bO&j!cO&k!dOe#Wix#Wi!m#Wi!n#Wi%q#Wi&n#Wi&o#Wi&p#Wi&q#Wi&r#Wi&s#Wi{#Wia#Wi%l#Wi%m#Wi`#Wi!i#WiT#Wi~O&l#Wi&m#Wi~P#-cO&l!fO&m!fO~P#-cOP!|OR!yO_!vOd.^Oy!wO|!{O!m!gO!n!gO!p#OO#Q#PO%p!cO%q!gO&[!bO&]!eO&a!aO&c[O&d!aO&e!aO&f!aO&g!bO&h!bO&i!bO&j!cO&k!dO&l!fO&m!fO&n!gO&o!gO&p!gOe#Wix#Wi&r#Wi&s#Wi{#Wia#Wi%l#Wi%m#Wi`#Wi!i#WiT#Wi~O&q#Wi~P#0dO&q!hO~P#0dOd.^Oe#Wix#Wi{#Wia#Wi!i#WiT#Wi~P!3SOe#cix#ci{#cia#ci!i#ciT#ci~P!?}Oe!eix!ei{!eia!ei%l!ei%m!ei`!ei!i!eiT!ei~P4YO!W.lOe!Oix!Oi{!Oia!Oi!i!OiT!Oi~P!DOOe#Tix#Ti{#Tia#Ti!i#TiT#Ti~P!HdO!p'hOe!hix!hi~O%y!ZOx&^i~O!^)yO~P$zO!^%SO%n%OOx&ta~P$zOe){Ox&ta~Oe#jax#ja~P4YO`)}O~O!m&`ax&`a~PNWOe*RO!m&`ax&`a~O{*TO!p'hO!s*UO~Ox*VO~O!p'hOe!wa!m!waP!waR!wa_!wad!wax!way!wa|!wa!n!wa#Q!wa%p!wa%q!wa&[!wa&]!wa&a!wa&c!wa&d!wa&e!wa&f!wa&g!wa&h!wa&i!wa&j!wa&k!wa&l!wa&m!wa&n!wa&o!wa&p!wa&q!wa&r!wa&s!wa%l!wa%m!wa`!wa~O{!wa!s!waa!wa!i!waT!wa~P#8[O!p'hOe!xa!m!xaP!xaR!xa_!xad!xax!xay!xa|!xa!n!xa#Q!xa%p!xa%q!xa&[!xa&]!xa&a!xa&c!xa&d!xa&e!xa&f!xa&g!xa&h!xa&i!xa&j!xa&k!xa&l!xa&m!xa&n!xa&o!xa&p!xa&q!xa&r!xa&s!xa%l!xa%m!xa`!xa~O{!xa!s!xaa!xa!i!xaT!xa~P#;UO_'cOe!{a!m!{a!p!{aP!{aR!{ad!{ax!{ay!{a|!{a!n!{a#Q!{a%p!{a%q!{a&[!{a&]!{a&a!{a&c!{a&d!{a&e!{a&f!{a&g!{a&h!{a&i!{a&j!{a&k!{a&l!{a&m!{a&n!{a&o!{a&p!{a&q!{a&r!{a&s!{a%l!{a%m!{a`!{a~O{!{a!s!{aa!{a!i!{aT!{a~P#>OOe%gO%m%gO`&ua~O%r!wa&W!wa'O!wa'P!wa'Q!wa'R!wa'S!wa'T!wa'U!wa'V!wa'W!wa~P#8[O%r!xa&W!xa'O!xa'P!xa'Q!xa'R!xa'S!xa'T!xa'U!xa'V!xa'W!xa~P#;UO%r!{a&W!{a'O!{a'P!{a'Q!{a'R!{a'S!{a'T!{a'U!{a'V!{a'W!{a~P#>OO`*[O~O!i)ROa&wq`&wqe&wq%m&wq~O&W*iO~Oa#eO!PkO~Oy*nO!d!_X&]!_Xe!_Xx!_X~Ok*pOl*pO~Ox&ZP~P!GXO!d*uO&]*sO~O`%^Xe%^X%m%^X~P!GXOe(iO%m(iO`&XX~O`*yO~O%y!ZO~O%l!eq%m!eq%r!eq&W!eq'O!eq'P!eq'Q!eq'R!eq'S!eq'T!eq'U!eq'V!eq'W!eq`!eq~P(}O%s*{O%y*{O%{*{O`%zP~O!i+SOe$RX!m$RX~Oe+TO!m&xX~O!m+VO~O!i+WO~Oe+XOx&yX~Ox+ZO~Ot+[O%y!ZO~O&c+_O~PNWO!i)RO%l$Xq%m$Xq`$Xq~O!i+aO~O`%gXe%gX%m%gX~P!NZOe)XO%m)XO`&zX~O`+eO~Oe+fO!p'hOa$]a~Oy+hO`$dXe$dX%m$dX~O`%iXe%iX%m%iX~P# ^Oe)bO%m)bO`&{X~O`+mO~O`%jXe%jX%m%jX~P#!gOe)gO%m)gO`&}X~O`+qO~O!p'hO%l$kq%m$kq`$kq~Oy$TO%s$SO%y!ZO%{$SOx&Va~Oe+sOx&Va~O%l$oq%m$oq`$oq~P4YO!p'hO&W+uO~Oa#eO~P4YO$u+wO~Oe!eqx!eq{!eqa!eq%l!eq%m!eq`!eq!i!eqT!eq~P4YOe#jix#ji~P4YO!^%SO%n%OOx&ti~P$zO!m+|O~O!p'hOe%_a!m%_ax%_aa%_a~O!m&`ix&`i~PNWOx,OO~O!p'hOe!xi!m!xiP!xiR!xi_!xid!xix!xiy!xi|!xi!n!xi#Q!xi%p!xi%q!xi&[!xi&]!xi&a!xi&c!xi&d!xi&e!xi&f!xi&g!xi&h!xi&i!xi&j!xi&k!xi&l!xi&m!xi&n!xi&o!xi&p!xi&q!xi&r!xi&s!xi%l!xi%m!xi`!xi~O{!xi!s!xia!xi!i!xiT!xi~P#NvO`#rie#ri%m#ri~P4YO%r!xi&W!xi'O!xi'P!xi'Q!xi'R!xi'S!xi'T!xi'U!xi'V!xi'W!xi~P#NvO!i)ROa&wy`&wye&wy%m&wy~O!i)RO%l$Xy%m$Xy`$Xy~O!p'hO%l$ky%m$ky`$ky~O%l$oy%m$oy`$oy~P4YO!p'hO&W,YO~Oa!Qq~P4YOe,[Ox&ZX~Ox,^O~O!d,aO&]*sO~Oa#eO~P$zOe(iO%m(iO`&Xa~Od,dO`cXecX~Oe,eO`%zX~O`,gO~Od,hO%lYy%mYy`Yy~OU#|O%s#|O%y#|O%{#|O!m&xa~Oe,kO!m&xa~Ot)PO!^)QO$V)QO%y!ZOx&ya~Oe,oOx&ya~O!i,qO~O!p'hOa$Wa%l$Wa%m$Wa`$Wae$Wa~O!^,sO~PNWOe)XO%m)XO`&za~Oe+fOa$]i~O%n%eOx&|P~Oe)bO%m)bO`&{a~Oe)gO%m)gO`&}a~Oy$TO%s$SO%y!ZO%{$SOx&Vi~O$u,{O~Oe#jqx#jq~P4YO!^%SO%n%OO~P$zO{,|O~P4YOe!uq!m!uq!p!uqP!uqR!uq_!uqd!uqx!uqy!uq|!uq!n!uq#Q!uq%p!uq%q!uq&[!uq&]!uq&a!uq&c!uq&d!uq&e!uq&f!uq&g!uq&h!uq&i!uq&j!uq&k!uq&l!uq&m!uq&n!uq&o!uq&p!uq&q!uq&r!uq&s!uq%l!uq%m!uq`!uq~O!i,}O{!uq!s!uqa!uqT!uq~P$+|O!i.gO%r!uq&W!uq'O!uq'P!uq'Q!uq'R!uq'S!uq'T!uq'U!uq'V!uq'W!uq~P$+|O!i)ROa&w!R`&w!Re&w!R%m&w!R~O!i)RO%l$X!R%m$X!R`$X!R~O!p'hO%l$k!R%m$k!R`$k!R~Ox-SO~Ox&Za~P!GXOe-UOx&Za~O`![ie![i%m![i~P4YO%s-YO%y-YO%{-YO~O%s*{O%y*{O%{*{O`%za~Oe-[O`%za~O!p'hO&g-_Oe$Ri!m$Ri~OU#|O%s#|O%y#|O%{#|O!m&xi~O!p'hO&W-bOe$Uix$Ui~Ot)PO!^)QO$V)QO%y!ZOx&yi~O!p'hOa$Wi%l$Wi%m$Wi`$Wie$Wi~O!p'hO&W-fO`$`ie$`i%m$`ix$`i~Oe-gOx&|X~Ox-iO~O%l$o!R%m$o!R`$o!R~P4YO!i)ROa&w!Z`&w!Ze&w!Z%m&w!Z~O%l$o!Z%m$o!Z`$o!Z~P4YOx&Zi~P!GXO`![qe![q%m![q~P4YO%s*{O%y*{O%{*{O`%zi~O&g-_Oe$Rq!m$Rq~Ot)PO!^)QO$V)QO%y!ZO~O!p'hO&W-tOe$Uqx$Uq~O!p'hOa$Wq%l$Wq%m$Wq`$Wqe$Wq~O%n%eOx&|a~Oe-wOx&|a~O!p'hOe!u!R!m!u!RP!u!RR!u!R_!u!Rd!u!Rx!u!Ry!u!R|!u!R!n!u!R#Q!u!R%p!u!R%q!u!R&[!u!R&]!u!R&a!u!R&c!u!R&d!u!R&e!u!R&f!u!R&g!u!R&h!u!R&i!u!R&j!u!R&k!u!R&l!u!R&m!u!R&n!u!R&o!u!R&p!u!R&q!u!R&r!u!R&s!u!R%l!u!R%m!u!R`!u!R~O{!u!R!s!u!Ra!u!R!i!u!RT!u!R~P$7zO%r!u!R&W!u!R'O!u!R'P!u!R'Q!u!R'R!u!R'S!u!R'T!u!R'U!u!R'V!u!R'W!u!R~P$7zO%s*{O%y*{O%{*{O~O!p'hOe%da!m%da&g%da~Oe$Uyx$Uy~P4YO`$`ye$`y%m$`yx$`y~P4YO%n%eOx&|i~Oe$U!Rx$U!R~P4YO!^.`O~P$zO!^.eO~P?}Ox,PO~O!d.QO~O!d.dO~Oa#eO!P.iO~Oy.kO~OWV&d&m&l_l&P%yk~",
  goto: "!6l'OPPPPPPPPPP'PPP'V']PPP'f'lPPP'tP)}PPPP*RP+wPPPP*R-w-wPP*RPP*R/zP1tP1y2t2t3RP*RP4T4W4^P4^4h4^4k4^P*RP6m8lP8t9u:qPP;gP:q:qP:q:qP:q:qPP:qPP*R;mP;m=e*R*RP*R@eAsCPDZEaFeGgHgIeJa*R*RKZKZKZ*RK^LvMOMU*RMY*R*RNp!!W!!^*R*RP!!j!!s!#VP!#ePPP!#h!#z!$v!%O!%n!&[P!&d'PP'PP!&|P!'b!'q'PP!(P!(`!(f!(j'PP!(m!(w'PP'PP'PP'PP'PPP'PP'PP'PP'PP'PP'P'P!(}'P!)Q!)W!)^!)d!)j!)p!)v!)|!*S!*^!*h!*n!*t!+O!+b!+h!+n!+t!,O!,U!,`!,jPPPPPPPPPPP!,v!-PP!-XPPP!-[PPP!1x!2O!2X!2vP!2y!2|!3^PP!3d!3g!5ePPPPPPPPPPPPPPPPPPP!5t!5wP!5z!6Y!6]!6`!6c!6f!6iXeOf#e%TQ#uqR&V#vS#tq#vV(p&S(s+PQ(r&SR+O(sQ*|(qV-Z,e-[-p$f_OTU]fklnop{}!Q!R!_!k!l!m!n!o!p!q!r!s!t!u!w!{!|#R#T#e#q$`%S%T%g&Q&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.iQ$RyQ&W#w`(d&O(f(i*n*s,[-U-oR+R(xT#U`#V$g_OTU]fklnop{}!Q!R!_!k!l!m!n!o!p!q!r!s!t!u!w!{!|#R#T#e#q$`%S%T%g&Q&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.i$f_OTU]fklnop{}!Q!R!_!k!l!m!n!o!p!q!r!s!t!u!w!{!|#R#T#e#q$`%S%T%g&Q&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.ia(d&O(f(i*n*s,[-U-o$f_OTU]fklnop{}!Q!R!_!k!l!m!n!o!p!q!r!s!t!u!w!{!|#R#T#e#q$`%S%T%g&Q&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.iQ$|!va(c&O(f(i*n*s,[-U-o$f_OTU]fklnop{}!Q!R!_!k!l!m!n!o!p!q!r!s!t!u!w!{!|#R#T#e#q$`%S%T%g&Q&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.iT*m(b.lV#kk{.iW![W$i'Z)wf$Uz|#d#l$T$Y&s)l)t+s,w`(g&O(f(i*n*s,[-U-oW(|&Y+X,o-cQ*z(mR+])Qg$Uz|#d#l$T$Y&s)l)t+s,wQ#fdQ#zsS$m!_.QQ%}#mQ&l$RQ&q$WQ'V._S(o&Q.dS*m(b.lQ+v)qQ,c*uQ,z+xQ-X,aQ-j,yR-y-kR&P#nQ(k&OR*v(ia(g&O(f(i*n*s,[-U-oR*o(c|]O]fnop!_!k!l!m!n!o!p!q!r!s!t!u#e#q%T&Q`(e&O(f(i*n*s,[-U-o#i-|TUkl{}!Q!R!w!{!|#R#T$`%S%g&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.i|XO]fnop!_!k!l!m!n!o!p!q!r!s!t!u#e#q%T&QS#om.m#h.hTUkl{}!Q!R!w!{!|#R#T$`%S%g&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.iR.j!XQ!]WV'Y$i'Z)w!Q%W!y$h%Z%[%]%a&_&j'd'f'm'o([)R*R*i+S+_+f,s,}-_.^.kd%l#S&p(_+W+a,q.a.b.e.gQ'p%bQ'z.cR*O'c!Q%Y!y$h%Z%[%]%a&_&j'd'f'm'o([)R*R*i+S+_+f,s,}-_.^.kd%m#S&p(_+W+a,q.a.b.e.gT'q%b.c!g%^!y#S$h%Z%[%]%a&_&j&p'd'f'm'o([(_)R*R*i+S+W+_+a+f,q,s,}-_.^.a.b.e.g.kX'e%W%Y%l%m|]O]fnop!_!k!l!m!n!o!p!q!r!s!t!u#e#q%T&Q#i-|TUkl{}!Q!R!w!{!|#R#T$`%S%g&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.i|]O]fnop!_!k!l!m!n!o!p!q!r!s!t!u#e#q%T&Qd!n^$l$r$s$t$u$v$w$x(n#h-|TUkl{}!Q!R!w!{!|#R#T$`%S%g&o&r&v']'^'s(^(a)s)u)y){*U*u+u+w+{,Y,a,{-b-f-t-|-}.O.P.Q.R.S.T.U.V.W.X.Y.Z.[.].`.d.i!s.U!V#j#n$Z$[$]$}%c%d%k%o&u&|&}'O'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zj!k^$l$o$p$q$r$s$t$u$v$w$x(n!y.R!V#j#n$Z$[$]$}%c%d%k%o&u&y&z&{&|&}'O'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zh!l^$l$p$q$r$s$t$u$v$w$x(n!w.S!V#j#n$Z$[$]$}%c%d%k%o&u&z&{&|&}'O'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zf!m^$l$q$r$s$t$u$v$w$x(n!u.T!V#j#n$Z$[$]$}%c%d%k%o&u&{&|&}'O'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zb!o^$l$s$t$u$v$w$x(n!q.V!V#j#n$Z$[$]$}%c%d%k%o&u&}'O'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-z`!p^$l$t$u$v$w$x(n!o.W!V#j#n$Z$[$]$}%c%d%k%o&u'O'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-z^!q^$l$u$v$w$x(n!m.X!V#j#n$Z$[$]$}%c%d%k%o&u'P'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-z[!r^$l$v$w$x(n!k.Y!V#j#n$Z$[$]$}%c%d%k%o&u'Q'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zY!s^$l$w$x(n!i.Z!V#j#n$Z$[$]$}%c%d%k%o&u'R'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zW!t^$l$x(n!g.[!V#j#n$Z$[$]$}%c%d%k%o&u'S'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zU!u^$l(n!e.]!V#j#n$Z$[$]$}%c%d%k%o&u'U'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zR$|!vt!x^!`#p#r$l$n$o$p$q$r$s$t$u$v$w$x&R(n#T$b!V#j#n$Z$[$]$d$e$f$}%c%d%k%o&u&x&y&z&{&|&}'O'P'Q'R'S'U'W'a)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zQ%Q!wV)z'^){+{X%P!w'^){+{T%U!x$b#y!z^!V!`#j#n#p#r$Z$[$]$d$e$f$l$n$o$p$q$r$s$t$u$v$w$x$}%c%d%k%o&R&u&x&y&z&{&|&}'O'P'Q'R'S'U'W'a(n)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-z#y!}^!V!`#j#n#p#r$Z$[$]$d$e$f$l$n$o$p$q$r$s$t$u$v$w$x$}%c%d%k%o&R&u&x&y&z&{&|&}'O'P'Q'R'S'U'W'a(n)o)q)v)x*Y*j*l+x+z+},b,x,y-R-W-k-s-u-zQ%i!|R't%gS%f!|%g])W&^)X+h-g-w-{Q(v&UQ+Q(wR-^,hWeOf#e%TQ)Z&^Q)d&cQ+b)XR+j)bibOcf#e%T&^&c&g)V)X)b)gR#YaQ#yrQ%r#[Q&]#{Q(P%sQ(R%uR*`(QQ&[#yQ&b#}Q&f$OQ&i$PQ&k$QQ(O%rQ(U%vQ(X%wQ(Z%xQ(]%yQ)U&]Q*_(PQ*b(RR,S*`Q(z&XV,j+T,k-aQ#}uQ$OvQ$PwQ$QxQ%v#`Q%w#aQ%x#bQ%y#cX(y&X+T,k-aQ&Z#yS'}%r&[Q)T&]S*^(O(PS*a(R)US,R*_*`Q,U*bR-P,SQ(}&YV,n+X,o-cQ)S&ZQ*]'}Q+`)TQ,Q*^Q,T*aQ-O,RQ-Q,UR-n-PQ&a#}Q&e$OS(T%v&bS(W%w&fQ*d(UR*f(XQ&`#}U(S%v&a&bS*c(T(UR,V*dQ)Z&^Q+b)XQ,u+hV-v-g-w-{Q&d$OU(V%w&e&fS*e(W(XR,W*fQ)d&cR+j)bT)a&c)bR+i)aQ&h$PS(Y%x&iR*g(ZQ)i&gR+n)gR#R^Q&T#tR(t&TQ,f*|R-],fQ#V`R%p#VQ!TPR$^!TQ$a!VR&w$aQ)m&mR+t)mQ,]*qR-V,]Q*t(hR,`*tQ(j&OS*w(j*xR*x(kQ'g%XS*S'g+gR+g)_Q$j!]R'[$jQ'_%QR)|'_Q%h!|S'u%h'vR'v%iWcOf#e%TS#Zc)V])V&^&c&g)X)b)gQ-`,iR-r-`Q+U(zR,l+UQ+Y(}R,p+YQ)Y&^S+c)Y+dR+d)ZQ-h,uR-x-hQ)c&cS+k)c+lR+l)dQ)h&gS+o)h+pR+p)iUgO#e%TS#hg#iR#ihQiOQ%{#eR'b%TUhO#e%TR#gfR*}(qW^Of#e%TS!VTUQ!`]U#jk{.iQ#nlS#pnoQ#rpQ$Z}Q$[!QQ$]!RQ$d-|S$e-}.OQ$f.PQ$l!_Q$n!kQ$o!lQ$p!mQ$q!nQ$r!oQ$s!pQ$t!qQ$u!rQ$v!sQ$w!tQ$x!uW$}!w'^){+{Q%c!{S%d!|%gQ%k#RQ%o#TQ&R#qU&u$`&v)uQ&x.RQ&y.SQ&z.TQ&{.UQ&|.VQ&}.WQ'O.XQ'P.YQ'Q.ZQ'R.[Q'S.]Q'U.QQ'W.`Q'a%SQ(n&QQ)o&oQ)q&rQ)v.dQ)x']Q*Y'sQ*j(^Q*l(aQ+x)sQ+z)yQ+}*UQ,b*uQ,x+uQ,y+wQ-R,YQ-W,aQ-k,{Q-s-bQ-u-fR-z-tQ!WTR!YUQ#mkQ$W{R._.iQ$VzQ$X|Q%z#dQ%|#lQ&m$TQ&t$YQ)r&sU+r)l+s,wR+y)tR&n$TR(l&OS(h&O(iS*q(f*nQ,_*sV-T,[-U-oQ*r(fR,Z*nR!^WY%X!y%['d'm.kQ%n#SQ'T.^Q'X$hQ'i%ZQ'k%]Q'n%aQ'x.aQ'y.bQ)_&_Q)k&jQ)p&pU*Q'f*R+fQ*X'oQ*Z.eQ*h([Q*k(_Q+^)RQ,X*iQ,i+SQ,m+WQ,r+_Q,t+aQ-d,qQ-e,sQ-l,}Q-m.gR-q-_Q%_!yQ'j%[Q*P'dQ*W'mR.f.kR%R!wR%j!|`dOf#e%T&^&c)X)bT)f&g)gR({&XR)O&YR)[&^R)e&cR,v+hR)j&g",
  nodeNames: "\u26A0 { { < ( FormatSpec None LineComment DocComment Program ImportDeclaration import pkg ImportPath Namespace . } { ImportList ImportName as , c String Escape Interpolation { Integer Float Char CString Escape Boolean true false null self VariableName TypeName ConstName ) ( ParenthesizedExpression ] [ ListExpression IfExpression if LetCondition const VariableDefinition ConstDefinition TupleBinding Block else MatchExpression match MatchBody MatchArm BindingPattern mut VariantPattern PatternArgs LiteralPattern ArithOp TuplePattern => ClosureExpression async ClosureParams ClosureParam : TypeName QualifiedType GenericType > < TypeArgs ? OptionalType ArrayType ; TupleType FunctionType fn PointerType HandleType shared weak AnyType any void UnaryExpression LogicOp ! BitOp BitOp HandleExpression AwaitExpression await BinaryExpression ArithOp ArithOp BitOp BitOp BitOp RangeOp CompareOp LogicOp LogicOp LogicOp CastExpression MemberExpression PropertyName TupleIndex DerefOp CallExpression ArgList Argument ArgumentName Block GenericExpression TypeArgs IndexExpression StructLiteral StructLiteralBody Entry FieldName TryExpression UnwrapExpression link ImportAlias FunctionDeclaration Attribute @ AttributeName pub export unsafe FunctionName TypeParams TypeParam TypeDefinition ParamList Param own ReturnType ExternDeclaration extern StructDeclaration struct Implements implements StructBody FieldDeclaration EnumDeclaration enum EnumBody Variant VariantName VariantFields InterfaceDeclaration interface InterfaceBody FunctionSignature TypeAlias type TestDeclaration test VariableDeclaration var WhileStatement while ForStatement for in ReturnStatement return BreakStatement break ContinueStatement continue AssertStatement assert DeferStatement defer UnsafeBlock AssignStatement AssignOp ExpressionStatement",
  maxTerm: 284,
  context: trackContext,
  nodeProps: [
    ["openedBy", 16, "{", 40, "(", 43, "[", 75, "<"],
    ["closedBy", 17, "}", 41, ")", 44, "]", 76, ">"]
  ],
  skippedNodes: [0, 7, 8],
  repeatNodeCount: 22,
  tokenData: "2{~RvXY#iYZ#w]^#ipq#iqr#|rs$Zuv$`vw$mwx%Sxy']yz'bz{'g{|'||}(c}!O(h!O!P(}!P!Q)d!Q!R+_!R![-Y![!].j!]!^.o!^!_.t!_!`/c!`!a/x!a!b/}!b!c0[!c!}0a!}#O0r#P#Q0w#Q#R0|#R#S1Z#T#V1Z#V#W1l#W#o1Z#o#p2V#p#q2[#q#r2q#r#s2v~#nR%u~XY#i]^#ipq#i~#|O%v~~$RP#Q~!_!`$U~$ZO&o~~$`O%|~~$eP&e~!_!`$h~$mO'S~~$rQ&c~vw$x!_!`$}~$}O&q~~%SO'T~~%VVOY%lZw%lx#O%l#O#P%w#P;'S%l;'S;=`'V<%lO%l~%oPwx%r~%wOm~~%zUOY%lZ#i%l#i#j&^#j;'S%l;'S;=`'V<%lO%l~&aQwx%r#o#p&g~&jVOY&gZw&gx#q&g#q#r%l#r;'S&g;'S;=`'P<%lO&g~'SP;=`<%l&g~'YP;=`<%l%l~'bOy~~'gOx~~'lQ&a~uv'r!_!`'w~'wO&f~~'|O'Q~~(RQ&g~uv(X!_!`(^~(^O&h~~(cO'O~~(hOe~~(mQ&[~uv(s!_!`(x~(xO&i~~(}O'P~~)SP_~!O!P)V~)[P&l~!_!`)_~)dO&m~~)iQ&d~!P!Q)o!_!`+Y~)tUV~OY*WZ!P*W!P!Q*o!Q;'S*W;'S;=`*i<%lO*W~*]SV~OY*WZ;'S*W;'S;=`*i<%lO*W~*lP;=`<%l*W~*vSW~V~OY*oZ;'S*o;'S;=`+S<%lO*o~+VP;=`<%l*o~+_O'R~~+dZk~!O!P,V!Q![-Y!d!e-n!g!h,n!q!r-|!z!{.X#R#S-Y#U#V-n#X#Y,n#c#d-|#l#m.X~,YP!Q![,]~,bSl~!Q![,]!g!h,n#R#S,]#X#Y,n~,qR{|,z}!O,z!Q![-Q~,}P!Q![-Q~-VPl~!Q![-Q~-_Tk~!O!P,V!Q![-Y!g!h,n#R#S-Y#X#Y,n~-sRk~!Q!R-n!R!S-n#R#S-n~.RQk~!Q!Y-|#R#S-|~.^Sk~!Q![.X!c!i.X#R#S.X#T#Z.X~.oO!i~~.tO!s~~.yQ!n~!^!_/P!_!`/^~/UP&j~!_!`/X~/^O'W~~/cO&p~~/hQ&WW!_!`/n!`!a/s~/sO&n~S/xO!dS~/}O!m~~0SP!p~!a!b0V~0[O&s~~0aO#z~~0fS%{~!Q![0a!c!}0a#R#S0a#T#o0a~0wO|~~0|O{~~1RP&k~!_!`1U~1ZO'V~~1`S%y~!Q![1Z!c!}1Z#R#S1Z#T#o1Z~1qT%y~rs2Q!Q![1Z!c!}1Z#R#S1Z#T#o1Z~2VO&P~~2[Oa~~2aQ&]~!_!`2g#p#q2l~2lO'U~~2qO&r~~2vO`~~2{O&b~",
  tokenizers: [uniTokens, 2, 3, new import_lr2.LocalTokenGroup("#P~RRrs[#O#Pa#o#p!y~aO&v~~dUOYvZ#iv#i#j{#j;'Sv;'S;=`!s<%lOv~{Oh~~!QPh~#o#p!T~!WVOY!TZr!Ts#q!T#q#rv#r;'S!T;'S;=`!m<%lO!T~!pP;=`<%l!T~!vP;=`<%lv~#OOj~~", 92, 229), new import_lr2.LocalTokenGroup("y~RQrsX#O#P^~^O&R~~aSOYmZ;'Sm;'S;=`r<%lOm~rOo~~uP;=`<%lm~", 40, 232)],
  topRules: { "Program": [0, 9] },
  specialized: [{ term: 227, get: (value, stack) => specializeCap(value, stack) << 1, external: specializeCap }, { term: 225, get: (value) => spec_identifier[value] || -1 }],
  tokenPrec: 7682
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
