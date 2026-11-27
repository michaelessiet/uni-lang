// Prism language component for Uni. Load it after Prism:
//   <script src="prism.js"></script><script src="prism-uni.js"></script>
// or in Node: global.Prism = require("prismjs"); require("./prism-uni.js")
(function (Prism) {
  var keywords = "any|as|assert|async|await|break|const|continue|defer|else|enum|export|extern|fn|for|if|implements|import|in|interface|match|mut|own|pub|return|shared|struct|test|type|unsafe|var|void|weak|while"

  // `{` ... `}` with braces and strings inside, three levels deep: enough for
  // "{if ok { "yes" } else { "no" }}". A regular expression cannot go deeper.
  var inner = /"(?:\\.|[^"\\\r\n])*"/.source
  var braces = /\{(?:[^{}"\r\n]|<str>|<self>)*\}/.source.replace(/<str>/g, inner)
  for (var i = 0; i < 2; i++) braces = braces.replace(/<self>/g, function () { return braces })
  braces = braces.replace(/<self>/g, "[^\\s\\S]")

  var escape = /\\(?:u\{[0-9a-fA-F]*\}|.)/

  Prism.languages.uni = {
    "comment": {
      pattern: /\/\/.*/,
      greedy: true
    },
    "c-string": {
      pattern: /\bc"(?:\\.|[^"\\\r\n])*"/,
      greedy: true,
      alias: "string",
      inside: {
        "escape": escape
      }
    },
    // A multi-line string runs to the next three quotes; its `inside` is the string's, below.
    "multiline-string": {
      pattern: /"""(?:\\[\s\S]|[^\\])*?"""/,
      greedy: true,
      alias: "string"
    },
    "string": {
      pattern: RegExp(/"(?:\\.|[^"\\\r\n{}]|<braces>)*"/.source.replace(/<braces>/g, function () { return braces })),
      greedy: true,
      inside: {
        "escape": escape,
        "interpolation": {
          pattern: RegExp(braces),
          inside: {
            "interpolation-punctuation": {
              pattern: /^\{|\}$/,
              alias: "punctuation"
            },
            "format-spec": {
              pattern: /:(?=[<>.x\d])(?:[<>]\d+|\d*)(?:\.\d+)?x?$/,
              alias: "symbol"
            },
            "expression": {
              pattern: /[\s\S]+/,
              inside: null // set below
            }
          }
        }
      }
    },
    "char": {
      pattern: /'(?:[^'\\\r\n]|\\(?:u\{[0-9a-fA-F]*\}|.))'/,
      greedy: true
    },
    "attribute": {
      pattern: /@[A-Za-z_]\w*/,
      alias: "annotation"
    },
    "function-definition": {
      pattern: /(\bfn\s+)[A-Za-z_]\w*/,
      lookbehind: true,
      alias: "function"
    },
    "class-name": [
      {
        pattern: /(\b(?:struct|enum|interface|type|implements)\s+)[A-Z]\w*/,
        lookbehind: true
      }
    ],
    // A name after a dot or before a colon is never a keyword:
    // `token.type`, `items.any(f)`, `Token { type: "x" }`.
    "method": {
      pattern: /(\.)[a-z_]\w*(?=\()/,
      lookbehind: true,
      alias: "function"
    },
    "property": {
      pattern: /(\.)[a-z_]\w*/,
      lookbehind: true
    },
    "field-name": RegExp("\\b(?:" + keywords + ")\\b(?=[ \\t]*:)"),
    "keyword": RegExp("\\b(?:" + keywords + ")\\b"),
    "boolean": /\b(?:false|true)\b/,
    "constant": /\b(?:null|None|[A-Z][A-Z0-9_]+)\b/,
    "self": {
      pattern: /\bself\b/,
      alias: "keyword"
    },
    "builtin": /\b(?:i8|i16|i32|i64|u8|u16|u32|u64|f32|f64|bool|char|str|String|List|Map|Set|Box|Result|Task|Mutex|Channel|Error|Arena)\b/,
    "type-name": {
      pattern: /\b[A-Z]\w*\b/,
      alias: "class-name"
    },
    "function": /\b[a-z_]\w*(?=\()/,
    "number": /\b(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)\b/,
    "operator": /=>|\?\?|&&|\|\||\.\.=?|<<=?|[+\-*]%|[-+*\/%&|^!=<>]=?|[~?]/,
    "punctuation": /[{}[\]();,.:@]/
  }

  Prism.languages.uni.string.inside.interpolation.inside.expression.inside = Prism.languages.uni
  Prism.languages.uni["multiline-string"].inside = Prism.languages.uni.string.inside
}(Prism))
