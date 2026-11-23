// Writes dist/uni.cjs (CommonJS) and dist/uni.browser.js (a plain script
// that registers the language with a global `hljs`) from uni.js.
import {readFileSync, writeFileSync, mkdirSync} from "node:fs"

const source = readFileSync(new URL("./uni.js", import.meta.url), "utf8")
const body = source.replace("export default function uni(hljs)", "function uni(hljs)")
if (body == source) throw new Error("uni.js: expected `export default function uni(hljs)`")

mkdirSync(new URL("./dist/", import.meta.url), {recursive: true})
writeFileSync(new URL("./dist/uni.cjs", import.meta.url), body + "\nmodule.exports = uni\nmodule.exports.default = uni\n")
writeFileSync(new URL("./dist/uni.browser.js", import.meta.url),
  "(function () {\n" + body + "\nif (typeof hljs != \"undefined\") hljs.registerLanguage(\"uni\", uni)\n})()\n")
