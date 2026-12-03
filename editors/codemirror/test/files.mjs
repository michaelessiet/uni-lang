// The real Uni sources every highlighter in editors/ is tested on.
import {readdirSync, statSync, readFileSync, existsSync} from "node:fs"
import {join, dirname, relative} from "node:path"
import {fileURLToPath} from "node:url"

export const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..")

function walk(dir, out) {
  for (const name of readdirSync(dir).sort()) {
    const path = join(dir, name)
    if (statSync(path).isDirectory()) {
      if (name != "errors" && name != "draft") walk(path, out)
    } else if (name.endsWith(".uni")) {
      out.push(path)
    }
  }
  return out
}

// The examples, the standard library, the compiler's test programs, the
// conformance programs that compile (one with a `.expected` is meant not to),
// and the interface proposal's examples.
export function uniFiles() {
  const out = []
  for (const dir of ["examples", "compiler/std", "compiler/tests/programs"]) walk(join(repo, dir), out)
  const conformance = join(repo, "compiler", "tests", "conformance")
  for (const path of walk(conformance, [])) {
    if (!existsSync(path.slice(0, -".uni".length) + ".expected")) out.push(path)
  }
  walk(join(repo, "docs", "proposals", "ui"), out)
  return out.map(path => ({path, name: relative(repo, path), text: readFileSync(path, "utf8")}))
}

export const fixture = readFileSync(join(repo, "editors", "codemirror", "test", "fixture.uni"), "utf8")

// The text pieces of highlighted HTML (nested <span class="...">), each with
// its offset in the plain text and the classes of the spans around it.
export function htmlSpans(html) {
  const spans = [], stack = []
  let pos = 0
  for (const part of html.match(/<span[^>]*>|<\/span>|[^<]+/g) || []) {
    if (part == "</span>") {
      stack.pop()
    } else if (part.startsWith("<span")) {
      const cls = /class="([^"]*)"/.exec(part)
      stack.push(cls ? cls[1] : "")
    } else {
      const text = part.replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"')
        .replace(/&#x27;|&#39;/g, "'").replace(/&amp;/g, "&")
      spans.push({from: pos, to: pos + text.length, text, classes: stack.join(" ").split(/\s+/).filter(Boolean)})
      pos += text.length
    }
  }
  return spans
}

// The offset of `token` where it appears inside `context` in `text`.
export function offsetOf(text, token, context = token) {
  const at = text.indexOf(context)
  if (at < 0) throw new Error(`no ${JSON.stringify(context)} in the text`)
  return at + context.indexOf(token)
}
