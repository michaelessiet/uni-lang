// Bundles the Monaco Editor API into one CommonJS file (test/.cache/monaco.cjs)
// so that Node can load it: the published ESM build imports CSS files.
import {build} from "esbuild"
import {existsSync} from "node:fs"
import {fileURLToPath} from "node:url"

const outfile = fileURLToPath(new URL("./.cache/monaco.cjs", import.meta.url))
if (!existsSync(outfile)) {
  await build({
    entryPoints: ["monaco-editor/esm/vs/editor/editor.api.js"],
    bundle: true,
    format: "cjs",
    platform: "browser",
    outfile,
    loader: {".css": "empty", ".ttf": "empty"},
    logLevel: "error"
  })
}
