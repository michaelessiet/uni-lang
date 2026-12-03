// Ace mode for Uni, in the format of ace-builds (src-noconflict).
// Load it after ace.js, then: editor.session.setMode("ace/mode/uni")
ace.define("ace/mode/uni_highlight_rules", ["require", "exports", "module", "ace/lib/oop", "ace/mode/text_highlight_rules"], function (require, exports, module) {
  "use strict";

  var oop = require("../lib/oop");
  var TextHighlightRules = require("./text_highlight_rules").TextHighlightRules;

  var keywords = "any|as|assert|async|await|break|const|continue|defer|else|enum|export|extern|fn|for|if|implements|import|in|interface|match|mut|own|pub|return|shared|struct|test|type|unsafe|var|void|weak|while";
  var escape = /\\(?:u\{[0-9a-fA-F]*\}|.)/;
  // A PascalCase name that is a variant or a constructor where it stands alone:
  // not ALL_CAPS (a constant), nor a name with a meaning of its own.
  var member = "(?!(?:None|Some|Ok|Err|String|List|Map|Set|Box|Result|Task|Mutex|Channel|Error|Arena)\\b)[A-Z](?![A-Z0-9_]*\\b)\\w*";
  var valueEnd = "(?=\\s*(?:$|[}),]|//))";

  var UniHighlightRules = function () {
    var keywordMapper = this.createKeywordMapper({
      "keyword": keywords,
      "constant.language": "true|false|null|None",
      "variable.language": "self",
      "support.type": "i8|i16|i32|i64|u8|u16|u32|u64|f32|f64|bool|char|str|String|List|Map|Set|Box|Result|Task|Mutex|Channel|Error|Arena",
      "support.function": "Some|Ok|Err"
    }, "identifier");

    function or(fallback) {
      return function (value) {
        var token = keywordMapper(value);
        return token == "identifier" ? fallback : token;
      };
    }

    var code = [
      {token: "comment.line.documentation", regex: /\/\/\/.*$/},
      {token: "comment.line.double-slash", regex: /\/\/.*$/},
      {token: "string.quoted.double", regex: /\bc"/, push: "cstring"},
      {token: "string.quoted.triple", regex: /"""/, push: "multiline"},
      {token: "string.quoted.double", regex: /"/, push: "string"},
      {token: "string.quoted.single", regex: /'(?:[^'\\]|\\(?:u\{[0-9a-fA-F]*\}|.))'/},
      {token: "constant.numeric", regex: /\b(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)\b/},
      {token: "meta.annotation", regex: /@[A-Za-z_]\w*/},

      // A name after a dot or before a colon is never a keyword:
      // token.type, items.any(f), Token { type: "x" }.
      {token: "keyword.operator", regex: /\.\.=?/},
      {token: ["punctuation.operator", "entity.name.function"], regex: /(\.)([a-z_]\w*)(?=\()/},
      {token: ["punctuation.operator", "variable.other.member"], regex: /(\.)([a-z_]\w*)/},
      {token: "identifier", regex: new RegExp("\\b(?:" + keywords + ")\\b(?=[ \\t]*:)")},

      // A variant or constructor written without its type where a value goes
      // (implicit members): `return Sent`, `== Sending`, `= End`, `=> Other`,
      // `[Info, Warning]`, and a line of a children block that is a name alone.
      {token: ["text", "constant.other.member"], regex: new RegExp("^(\\s*)(" + member + ")(?=\\s*(?://.*)?$)")},
      {token: ["keyword", "text", "constant.other.member"], regex: new RegExp("(return)(\\s+)(" + member + ")" + valueEnd)},
      {token: ["keyword.operator", "text", "constant.other.member"], regex: new RegExp("(==|!=)(\\s*)(" + member + ")(?=\\s*(?:$|[{}),&|]|//))")},
      {token: ["keyword.operator", "text", "constant.other.member"], regex: new RegExp("(=>)(\\s*)(" + member + ")(?=\\s*(?:$|[,}]|//))")},
      {token: ["keyword.operator", "text", "constant.other.member"], regex: new RegExp("(=)(\\s*)(" + member + ")" + valueEnd)},
      {token: "constant.other.member", regex: new RegExp("(?<=\\[(?:\\s*[A-Z]\\w*\\s*,)*\\s*)" + member + "(?=(?:\\s*,\\s*[A-Z]\\w*)+\\s*,?\\s*\\])")},
      {token: "constant.other.member", regex: new RegExp("(?<=\\[(?:\\s*[A-Z]\\w*\\s*,)+\\s*)" + member + "(?=\\s*,?\\s*\\])")},

      // `fn Seconds(n: i64): Duration`: a PascalCase function is a constructor.
      {token: ["keyword", "text", "entity.name.function.constructor"], regex: /(fn)(\s+)([A-Z]\w*)/},
      {token: ["keyword", "text", "entity.name.function"], regex: /(fn)(\s+)([A-Za-z_]\w*)/},
      // `Counter.increment`: a method of a type used as a value.
      {token: ["support.class", "punctuation.operator", "entity.name.function"], regex: /([A-Z]\w*)(\.)([a-z_]\w*)(?!\s*\()/},
      {token: or("constant.other"), regex: /[A-Z][A-Z0-9_]+\b/},
      // `Text("Hi")`, `Seconds(5)`: a call of a variant or constructor.
      {token: or("entity.name.function.constructor"), regex: /[A-Z]\w*(?=\()/},
      {token: or("support.class"), regex: /[A-Z]\w*/},
      {token: or("support.function"), regex: /[a-z_]\w*(?=\()/},
      {token: keywordMapper, regex: /[a-z_]\w*/},

      {token: "keyword.operator", regex: /=>|\?\?|&&|\|\||<<=?|>>=?|[+\-*]%|[-+*\/%&|^!=<>]=?|[~?]/},
      {token: "paren.lparen", regex: /[(\[]/},
      {token: "paren.rparen", regex: /[)\]]/},
      {token: "punctuation.operator", regex: /[,.:;]/},
      {token: "text", regex: /\s+/}
    ];

    this.$rules = {
      start: [
        {include: "code"},
        {token: "paren.lparen", regex: /\{/},
        {token: "paren.rparen", regex: /\}/}
      ],
      code: code,
      // A string never runs past its line.
      string: [
        {token: "string.quoted.double", regex: /"/, next: "pop"},
        {token: "constant.language.escape", regex: escape},
        {token: "paren.quasi.start", regex: /\{/, push: "interpolation"},
        {token: "string.quoted.double", regex: /$/, next: "pop"},
        {defaultToken: "string.quoted.double"}
      ],
      // A multi-line string runs to the next `"""`; `"` and `""` inside it are text.
      multiline: [
        {token: "string.quoted.triple", regex: /"""/, next: "pop"},
        {token: "constant.language.escape", regex: escape},
        {token: "paren.quasi.start", regex: /\{/, push: "interpolation"},
        {defaultToken: "string.quoted.triple"}
      ],
      cstring: [
        {token: "string.quoted.double", regex: /"/, next: "pop"},
        {token: "constant.language.escape", regex: escape},
        {token: "string.quoted.double", regex: /$/, next: "pop"},
        {defaultToken: "string.quoted.double"}
      ],
      // The expression of "{expr}" or "{expr:spec}". Braces inside it pair
      // up: "{if ok { "yes" } else { "no" }}".
      interpolation: [
        {token: "paren.quasi.end", regex: /\}/, next: "pop"},
        {token: "constant.other.placeholder", regex: /:(?=[<>.x\d])(?:[<>]\d+|\d*)(?:\.\d+)?x?(?=\})/},
        {token: "paren.lparen", regex: /\{/, push: "braces"},
        {include: "code"}
      ],
      braces: [
        {token: "paren.rparen", regex: /\}/, next: "pop"},
        {token: "paren.lparen", regex: /\{/, push: "braces"},
        {include: "code"}
      ]
    };

    this.normalizeRules();
  };

  oop.inherits(UniHighlightRules, TextHighlightRules);

  exports.UniHighlightRules = UniHighlightRules;
});

ace.define("ace/mode/uni", ["require", "exports", "module", "ace/lib/oop", "ace/range", "ace/mode/text", "ace/mode/uni_highlight_rules", "ace/mode/folding/fold_mode"], function (require, exports, module) {
  "use strict";

  var oop = require("../lib/oop");
  var Range = require("../range").Range;
  var TextMode = require("./text").Mode;
  var UniHighlightRules = require("./uni_highlight_rules").UniHighlightRules;
  var BaseFoldMode = require("./folding/fold_mode").FoldMode;

  // Folds from an opening bracket at the end of a line to its match.
  var FoldMode = function () {};
  oop.inherits(FoldMode, BaseFoldMode);
  (function () {
    this.foldingStartMarker = /([{(\[])[^})\]]*$/;
    this.foldingStopMarker = /^[^{(\[]*([})\]])/;

    this.getFoldWidgetRange = function (session, foldStyle, row) {
      var line = session.getLine(row);
      var match = line.match(this.foldingStartMarker);
      if (match) return this.openingBracketBlock(session, match[1], row, match.index);
      match = line.match(this.foldingStopMarker);
      if (match && foldStyle == "markbeginend") {
        return this.closingBracketBlock(session, match[1], row, match.index + match[0].length);
      }
    };
  }).call(FoldMode.prototype);

  var Mode = function () {
    this.HighlightRules = UniHighlightRules;
    this.$behaviour = this.$defaultBehaviour;
    this.foldingRules = new FoldMode();
  };
  oop.inherits(Mode, TextMode);

  (function () {
    this.lineCommentStart = "//";
    this.$quotes = {'"': '"', "'": "'"};

    this.getNextLineIndent = function (state, line, tab) {
      var indent = this.$getIndent(line);
      if (state == "start" && /[{(\[]\s*(?:\/\/.*)?$/.test(line)) indent += tab;
      return indent;
    };

    // Typing a closing bracket on an empty line moves it back to the
    // indentation of the line that opened it.
    this.checkOutdent = function (state, line, input) {
      return /^\s+$/.test(line) && /^\s*[})\]]/.test(input);
    };

    this.autoOutdent = function (state, doc, row) {
      var line = doc.getLine(row);
      var match = line.match(/^(\s*)[})\]]/);
      if (!match) return;
      var column = match[1].length;
      var open = doc.findMatchingBracket({row: row, column: column + 1});
      if (!open || open.row == row) return;
      var indent = this.$getIndent(doc.getLine(open.row));
      doc.replace(new Range(row, 0, row, column), indent);
    };

    this.$id = "ace/mode/uni";
  }).call(Mode.prototype);

  exports.Mode = Mode;
});

(function () {
  ace.require(["ace/mode/uni"], function (m) {
    if (typeof module == "object" && typeof exports == "object" && module) {
      module.exports = m;
    }
  });
})();
