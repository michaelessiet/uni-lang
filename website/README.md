# The Uni docs site

This folder is the Uni documentation site, built with [Astro Starlight](https://starlight.astro.build).
Most pages are generated from the repository itself (`SPEC.md`, `docs/`, `examples/`, the
standard library's `///` comments, `uni explain` and `uni help`), so they cannot drift from the
compiler. The rest are written by hand: `src/content/docs/start/`, `learn/`, `agents/` and
`index.mdx`.

## Build it

```sh
cd compiler && cargo build --release        # the native compiler, used by every script below
rustup target add wasm32-wasip1             # once, for the in-browser compiler
cd ../website
npm install
npm run prepare-site                        # sync pages, record outputs, build the playground
npm run dev                                 # http://localhost:4321
npm run build                               # static site in dist/
```

`npm run prepare-site` runs three steps, which you can run on their own:

| Step | What it does |
| --- | --- |
| `npm run sync` | Writes the generated pages into `src/content/docs/` and the data files into `src/generated/` (std API, error codes). |
| `npm run outputs` | Runs every runnable code block, natively and in WebAssembly, and records what it prints in `src/generated/outputs.json`. Results are cached by the code and the compiler version. `npm run outputs:check` also fails when a handwritten page's written output disagrees. |
| `npm run playground` | Builds the compiler for `wasm32-wasip1` and copies it, Clang and the WASI headers into `public/playground/`. |

Generated folders are git-ignored. To change a generated page, change its source.

Astro caches rendered pages, and the cache does not notice new recorded outputs, so
`npm run build` passes `--force`. After `npm run outputs`, start the dev server with
`npx astro dev --force` to see them.

## Host it on Cloudflare

The site is a Cloudflare Worker that serves `dist/` as static files, with no code of its own
(`wrangler.jsonc`). `public/_headers` sets how long browsers cache files.

`.github/workflows/docs.yml` builds the site on every push to `main` and deploys it, once the
repository has these settings (Settings > Secrets and variables > Actions):

| Name | Kind | What it is |
| --- | --- | --- |
| `CLOUDFLARE_API_TOKEN` | secret | A Cloudflare API token made from the "Edit Cloudflare Workers" template. |
| `CLOUDFLARE_ACCOUNT_ID` | secret | The account ID shown on the Cloudflare dashboard's Workers & Pages page. |
| `DOCS_URL` | variable | The site's address, such as `https://uni-docs.example.workers.dev`. Optional: links in `llms.txt` and the sitemap use it. |

Without the two secrets the workflow still builds and checks the site, and skips the deploy.
It also builds, without deploying, pull requests that change `website/`. To deploy by hand
instead, run `npx wrangler login` once, then `npm run build` and `npx wrangler deploy`.
A custom domain is added on the Worker's page in the dashboard, under Settings > Domains & Routes.

Cloudflare serves no file over 25 MiB, and Clang's `llvm.core.wasm` is about 74 MB. So
`npm run playground` gzips every toolchain file over 8 MiB and cuts it into parts of at most
20 MiB (`clang/llvm.core.wasm.gz.0`, `.gz.1`), listed in `clang/packed.json`, and the worker
joins and unzips them in the browser. It stops with an error if any file is still too big.

## How the Run button works

Everything runs in the reader's browser, in a Web Worker:

1. `uni.wasm`, the Uni compiler built for WebAssembly, checks the program and emits C (`uni emit-c`).
2. Clang and LLD, built for WebAssembly by [YoWASP](https://yowasp.org), compile that C and the
   runtime headers into a `wasm32-wasip1` program. `wasi/uni-wasi.h` fills the few gaps in WASI
   (temporary files, `flock`, `dlopen`, process stand-ins).
3. The program runs under [`@bjorn3/browser_wasi_shim`](https://github.com/bjorn3/browser_wasi_shim),
   with standard input from the page, an in-memory `/tmp` and a 15 second limit.

The first run downloads about 30 MB, which the browser then caches. WebAssembly has
no threads, network or child processes here, so `spawn` work runs one task at a time, and
programs that open sockets, start processes or need native libraries (GPU, fonts, images) show
their recorded output with a note instead of a Run button.

## Agent support

The site serves what coding agents read:

- `/llms.txt`, `/llms-full.txt` and `/llms-small.txt` (from `starlight-llms-txt`)
- every page as Markdown: add `.md` to its URL, or use the "Markdown" link at the top of the page
- `/docs-index.json` (every page's Markdown), `/std-api.json` and `/errors.json`

The skill (`../skills/uni`), the MCP server (`../mcp`) and the Claude Code plugin
(`../.claude-plugin`) live at the repository root; see `src/content/docs/agents/`.
