// External tokens and the context tracker of the Uni grammar: the parts of
// Uni's syntax that depend on what is around a token (see uni.grammar).
import {ExternalTokenizer, ContextTracker} from "@lezer/lr"
import * as t from "./parser.terms.js"

const NL = 10, CR = 13, SPACE = 32, TAB = 9

const KEYWORD_NAMES = new Set([
  "any", "as", "assert", "async", "await", "break", "const", "continue", "defer", "else",
  "enum", "export", "extern", "fn", "for", "if", "implements", "import", "in", "interface", "match",
  "mut", "own", "pub", "return", "shared", "struct", "test", "type", "unsafe", "var",
  "void", "weak", "while"
])

function isWordStart(c) {
  return (c >= 97 && c <= 122) || (c >= 65 && c <= 90) || c == 95
}
function isWordChar(c) {
  return isWordStart(c) || (c >= 48 && c <= 57)
}

// The context: a stack of open brackets, with a `header` entry between
// `if`/`while`/`for`/`match` and the `{` of their body. In a header a `{`
// opens the body, never a struct literal or a trailing block.
class Context {
  constructor(parent, header) {
    this.parent = parent
    this.header = header
    this.hash = ((parent ? parent.hash * 31 : 7) + (header ? 3 : 5)) | 0
  }
}

const root = new Context(null, false)

function pop(context) {
  while (context.header && context.parent) context = context.parent
  return context.parent || root
}

export const trackContext = new ContextTracker({
  start: root,
  shift(context, term) {
    switch (term) {
      case t._if: case t._while: case t._for: case t.match:
        return new Context(context, true)
      case t.braceL:
        return context.header ? new Context(context.parent, false) : new Context(context, false)
      case t.structBrace: case t.blockBrace: case t.InterpolationStart:
      case t.parenL: case t.closureOpen: case t.bracketL:
        return new Context(context, false)
      case t.braceR: case t.parenR: case t.bracketR:
        return pop(context)
      // A match guard's header ends at the arm's `=>`.
      case t.newline: case t.arrow:
        return context.header && context.parent ? context.parent : context
    }
    return context
  },
  hash(context) { return context.hash },
  strict: false
})

function wordAt(input, offset) {
  let word = ""
  for (let c; isWordChar(c = input.peek(offset)); offset++) word += String.fromCharCode(c)
  return word
}

// Whether the line after a newline continues the statement before it.
function continuesStatement(input) {
  let i = 1
  for (;;) {
    let c = input.peek(i)
    if (c == SPACE || c == TAB || c == CR || c == NL) {
      i++
    } else if (c == 47 && input.peek(i + 1) == 47) {
      while ((c = input.peek(i)) != NL && c >= 0) i++
    } else {
      break
    }
  }
  let c = input.peek(i), d = input.peek(i + 1)
  if (c == 46) return d != 46
  if ((c == 63 || c == 38 || c == 124) && d == c) return true
  return c == 101 && wordAt(input, i) == "else"
}

// `<` ... `>` holding only what a type can hold, followed by `(`, `.` or `{`.
function typeArgsAhead(input) {
  let depth = 1, parens = 0, i = 1
  for (; depth > 0; i++) {
    let c = input.peek(i)
    if (c == 60) depth++
    else if (c == 62) depth--
    else if (c == 40 || c == 91) parens++
    else if (c == 41 || c == 93) { if (--parens < 0) return false }
    else if (!(isWordChar(c) || c == SPACE || c == 44 || c == 63 || c == 59 || c == 42 || c == 46 || c == 58)) return false
    if (i > 400) return false
  }
  if (i == 2) return false
  while (input.peek(i) == SPACE) i++
  let c = input.peek(i)
  return c == 40 || c == 123 || (c == 46 && input.peek(i + 1) != 46)
}

// `(` ... `)` followed by `=>`.
function closureAhead(input) {
  let depth = 1, i = 1
  for (; depth > 0; i++) {
    let c = input.peek(i)
    if (c < 0 || i > 2000) return false
    if (c == 40) depth++
    else if (c == 41) depth--
    else if (c == 34) {
      for (i++; ; i++) {
        let s = input.peek(i)
        if (s < 0 || s == NL) return false
        if (s == 92) i++
        else if (s == 34) break
      }
    }
  }
  for (let c; (c = input.peek(i)) == SPACE || c == TAB;) i++
  return input.peek(i) == 61 && input.peek(i + 1) == 62
}

const SPEC = /^(?:[<>]\d+|\d*)(?:\.\d+)?x?$/

function formatSpecLength(input) {
  let spec = ""
  for (let i = 1; i < 16; i++) {
    let c = input.peek(i)
    if (c == 125) return spec.length && SPEC.test(spec) ? i : 0
    if (c < 0 || c == NL) return 0
    spec += String.fromCharCode(c)
  }
  return 0
}

export const uniTokens = new ExternalTokenizer((input, stack) => {
  let next = input.next
  if (next == NL) {
    if (stack.canShift(t.newline) && !continuesStatement(input)) {
      input.advance()
      input.acceptToken(t.newline)
    }
  } else if (isWordStart(next)) {
    let fieldOk = stack.canShift(t.fieldName), memberOk = stack.canShift(t.memberKw)
    if (!fieldOk && !memberOk) return
    let word = wordAt(input, 0), i = word.length
    if (word == "c" && input.peek(i) == 34) return
    if (fieldOk) {
      let j = i
      for (let c; (c = input.peek(j)) == SPACE || c == TAB;) j++
      if (input.peek(j) == 58) {
        input.advance(i)
        input.acceptToken(t.fieldName)
        return
      }
    }
    if (memberOk && KEYWORD_NAMES.has(word)) {
      input.advance(i)
      input.acceptToken(t.memberKw)
    }
  } else if (next == 123) {
    let context = stack.context
    if (context && context.header) return
    let i = -1
    for (let c; (c = input.peek(i)) == SPACE || c == TAB;) i--
    let before = input.peek(i)
    if (before == 41) {
      if (stack.canShift(t.blockBrace)) {
        input.advance()
        input.acceptToken(t.blockBrace)
      }
    } else if (before == 62 || isWordChar(before)) {
      if (before != 62) {
        while (isWordChar(input.peek(i - 1))) i--
        let first = input.peek(i)
        // A C header's struct may have a lowercase tag: `c.timeval {}`. The imports are not
        // known here, so this takes `c`, the name a C import goes by unless renamed.
        let cField = input.peek(i - 1) == 46 && input.peek(i - 2) == 99 && !isWordChar(input.peek(i - 3))
        if ((first < 65 || first > 90) && !cField) return
      }
      if (stack.canShift(t.structBrace)) {
        input.advance()
        input.acceptToken(t.structBrace)
      }
    }
  } else if (next == 60) {
    if (stack.canShift(t.genericOpen) && typeArgsAhead(input)) {
      input.advance()
      input.acceptToken(t.genericOpen)
    }
  } else if (next == 40) {
    // A condition or a guard is never a closure, so in `Some(x) if (x > 3) =>`
    // the `(` holds the guard.
    let context = stack.context
    if (context && context.header) return
    if (stack.canShift(t.closureOpen) && closureAhead(input)) {
      input.advance()
      input.acceptToken(t.closureOpen)
    }
  } else if (next == 62) {
    // `>>`, `>=` and `>>=` only where an operator can stand, so that the
    // closing `>>` of `List<List<i64>>` stays two tokens.
    let second = input.peek(1)
    if (second == 62 && input.peek(2) == 61 && stack.canShift(t.shiftRightAssign)) {
      input.advance(3)
      input.acceptToken(t.shiftRightAssign)
    } else if (second == 62 && stack.canShift(t.shiftRight)) {
      input.advance(2)
      input.acceptToken(t.shiftRight)
    } else if (second == 61 && stack.canShift(t.greaterEqual)) {
      input.advance(2)
      input.acceptToken(t.greaterEqual)
    }
  } else if (next == 58) {
    if (stack.canShift(t.FormatSpec)) {
      let length = formatSpecLength(input)
      if (length) {
        input.advance(length)
        input.acceptToken(t.FormatSpec)
      }
    }
  }
}, {contextual: true})

const CONSTANT = /^[A-Z][A-Z0-9_]+$/

// `None`, and names in UPPER_SNAKE_CASE (constants), told apart from types.
export function specializeCap(value) {
  if (value == "None") return t.noneKw
  return CONSTANT.test(value) ? t.constIdent : -1
}
