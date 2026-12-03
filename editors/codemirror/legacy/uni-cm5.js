// Uni mode for CodeMirror 5: CodeMirror.defineMode("uni"), MIME text/x-uni.
// For CodeMirror 6 use the package's main export instead.
(function (mod) {
  if (typeof exports == "object" && typeof module == "object") mod(require("codemirror"))
  else if (typeof define == "function" && define.amd) define(["codemirror"], mod)
  else mod(CodeMirror)
})(function (CodeMirror) {
  "use strict"

  function words(text) {
    var set = {}, list = text.split(" ")
    for (var i = 0; i < list.length; i++) set[list[i]] = true
    return set
  }

  var keywords = words(
    "any as assert async await break const continue defer else enum export extern fn for if implements " +
    "import in interface match mut own pub return shared struct test type unsafe var void weak while")
  var atoms = words("true false null None self")
  var builtinTypes = words("i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 bool char str")
  var formatSpec = /^:(?=[<>.x\d])(?:[<>]\d+|\d*)(?:\.\d+)?x?(?=\})/
  var number = /^(?:0[xX][0-9a-fA-F_]*|0[bB][01_]*|0[oO][0-7_]*|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)/
  var charLiteral = /^'(?:[^'\\\n]|\\(?:u\{[^}\n']*\}|.))'/
  var escape = /^\\(?:u\{[^}\n"]*\}|.)/

  CodeMirror.defineMode("uni", function (config) {
    var indentUnit = config.indentUnit

    // What the tokenizer is inside of: "string", "cstring", "triple" (a
    // multi-line string), or a number, the depth of braces inside a string
    // interpolation.
    function top(state) {
      return state.stack.length ? state.stack[state.stack.length - 1] : null
    }

    function tokenString(stream, state, interpolate) {
      if (stream.eat('"')) {
        state.stack.pop()
        return "string"
      }
      if (stream.match(escape)) return "string-2"
      if (stream.eat("\\")) return "string"
      if (interpolate && stream.eat("{")) {
        state.stack.push(0)
        return "bracket"
      }
      stream.next()
      stream.eatWhile(interpolate ? /[^"\\{]/ : /[^"\\]/)
      return "string"
    }

    // A multi-line string: `"` and `""` are text, and it ends at `"""`.
    function tokenTriple(stream, state) {
      if (stream.match('"""')) {
        state.stack.pop()
        return "string"
      }
      if (stream.match(escape)) return "string-2"
      if (stream.eat("\\")) return "string"
      if (stream.eat("{")) {
        state.stack.push(0)
        return "bracket"
      }
      stream.next()
      stream.eatWhile(/[^"\\{]/)
      return "string"
    }

    function tokenCode(stream, state) {
      if (stream.eatSpace()) return null
      var inside = top(state), ch = stream.peek()

      if (typeof inside == "number") {
        if (ch == "}" && inside == 0) {
          stream.next()
          state.stack.pop()
          return "bracket"
        }
        if (ch == ":" && inside == 0 && stream.match(formatSpec)) return "string-2"
      }
      if (ch == "/" && stream.match("//")) {
        stream.skipToEnd()
        return "comment"
      }
      if (ch == '"' && stream.match('"""')) {
        state.stack.push("triple")
        return "string"
      }
      if (ch == '"') {
        stream.next()
        state.stack.push("string")
        return "string"
      }
      if (ch == "c" && stream.match('c"')) {
        state.stack.push("cstring")
        return "string"
      }
      if (ch == "'" && stream.match(charLiteral)) return "string"
      if (/\d/.test(ch)) {
        // After a dot a number is a tuple field: `pair.0.1`.
        if (state.last == ".") stream.eatWhile(/\d/)
        else stream.match(number)
        return "number"
      }
      if (ch == "@" && stream.match(/^@[A-Za-z_]\w*/)) return "meta"
      if (/[A-Za-z_]/.test(ch)) {
        stream.eatWhile(/\w/)
        var word = stream.current(), afterDot = state.last == ".", afterFn = state.last == "fn"
        // A keyword after a dot, after `fn` (a method) or before a colon is a name.
        if (afterDot) return /^[A-Z]/.test(word) ? "type" : "property"
        if (afterFn) return "def"
        if (stream.match(/^[ \t]*:(?!:)/, false) && (keywords.propertyIsEnumerable(word) || state.inType)) return "property"
        if (keywords.propertyIsEnumerable(word)) return "keyword"
        // `select` is a keyword only before the `{` of a select statement.
        if (word == "select" && stream.match(/^[ \t]*\{/, false)) return "keyword"
        if (atoms.propertyIsEnumerable(word)) return "atom"
        if (builtinTypes.propertyIsEnumerable(word)) return "type"
        if (/^[A-Z][A-Z0-9_]+$/.test(word)) return "variable-2"
        // `return Sent`, `== Sending`: a PascalCase name alone where only a value
        // can go is a variant or a constructor of the type expected there.
        // (After `return`, a `{` opens a struct literal; after `==`, the body of an `if`.)
        if (/^[A-Z]/.test(word) && (state.last == "return" || state.last == "==" || state.last == "!=") &&
            !stream.match(state.last == "return" ? /^\s*[.{<(]/ : /^\s*[.<(]/, false)) return "atom"
        if (/^[A-Z]/.test(word)) return "type"
        return "variable"
      }
      stream.next()
      if (/[{(\[]/.test(ch)) {
        if (typeof inside == "number" && ch == "{") state.stack[state.stack.length - 1]++
        else if (typeof inside != "number") state.depth++
        return "bracket"
      }
      if (/[})\]]/.test(ch)) {
        if (typeof inside == "number" && ch == "}") state.stack[state.stack.length - 1]--
        else if (typeof inside != "number" && state.depth > 0) state.depth--
        return "bracket"
      }
      if (/[+\-*\/%=!<>?&|^~.]/.test(ch)) {
        if (ch != ".") stream.eatWhile(/[+\-*\/%=!<>?&|^~]/)
        else stream.match(/^\.=?/)
        return "operator"
      }
      return null
    }

    return {
      startState: function () {
        return {stack: [], depth: 0, last: null, inType: false, typeDepth: -1, pendingType: false}
      },

      copyState: function (state) {
        return {
          stack: state.stack.slice(), depth: state.depth, last: state.last,
          inType: state.inType, typeDepth: state.typeDepth, pendingType: state.pendingType
        }
      },

      token: function (stream, state) {
        // A string never runs past its line, except a multi-line one.
        if (stream.sol()) {
          while (state.stack.length && top(state) != "triple") state.stack.pop()
        }
        var inside = top(state), style
        if (inside == "triple") return tokenTriple(stream, state)
        if (inside == "string") return tokenString(stream, state, true)
        if (inside == "cstring") return tokenString(stream, state, false)
        var depthBefore = state.depth
        style = tokenCode(stream, state)
        if (style == null) return null
        var text = stream.current()
        if (style != "comment") {
          // Inside the braces of a struct, enum or interface, `name:` is a
          // field and `fn name` a method, whatever the name.
          if (style == "keyword" && (text == "struct" || text == "enum" || text == "interface")) {
            state.pendingType = true
          } else if (state.pendingType && text == "{") {
            state.pendingType = false
            state.typeDepth = depthBefore
          }
          if (state.typeDepth >= 0 && state.depth <= state.typeDepth && text == "}") state.typeDepth = -1
          state.inType = state.typeDepth >= 0 && state.depth == state.typeDepth + 1
          state.last = text
        }
        return style
      },

      indent: function (state, textAfter) {
        if (state.stack.length) return CodeMirror.Pass
        var closing = /^\s*[})\]]/.test(textAfter)
        return Math.max(0, state.depth - (closing ? 1 : 0)) * indentUnit
      },

      electricInput: /^\s*[})\]]$/,
      closeBrackets: "()[]{}''\"\"",
      lineComment: "//",
      fold: "brace"
    }
  })

  CodeMirror.defineMIME("text/x-uni", "uni")
})
