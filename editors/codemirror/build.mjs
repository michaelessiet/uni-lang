// Builds dist/ (ESM, CommonJS, types) and the demo bundle from src/.
// Run `npm run build:parser` first (or `npm run build`, which does both).
import {build} from "esbuild"
import {copyFileSync, mkdirSync} from "node:fs"

mkdirSync("dist", {recursive: true})

const lib = {
  entryPoints: ["src/index.js"],
  bundle: true,
  packages: "external",
  logLevel: "warning"
}
await build({...lib, format: "esm", outfile: "dist/index.js"})
await build({...lib, format: "cjs", outfile: "dist/index.cjs"})
copyFileSync("src/index.d.ts", "dist/index.d.ts")

// The demo is one script with CodeMirror inside, so demo/index.html opens
// straight from the file system.
await build({
  entryPoints: ["demo/demo.js"],
  bundle: true,
  minify: true,
  format: "iife",
  outfile: "demo/demo.bundle.js",
  logLevel: "warning"
})
