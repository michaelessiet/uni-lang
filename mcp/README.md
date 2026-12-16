# uni-docs MCP server

An [MCP](https://modelcontextprotocol.io) server for the Uni language. It gives an AI agent the
documentation and the compiler as tools, so it can look things up and check its own code
instead of guessing. It needs Node 18 or later and nothing else: no `npm install`.

| Tool | What it does |
|---|---|
| `search_docs` | Searches every page: lessons, guides, the language reference, the standard library, tools and error codes |
| `read_doc` | Reads a page as Markdown, by path (`/std/json/`) or URL |
| `list_docs` | Lists pages, or one section's pages |
| `std_api` | The standard library's modules, items and signatures |
| `explain_error` | What an error code means, with a wrong and a right example |
| `check_code` | `uni check --json`: diagnostics with machine-applicable fixes |
| `run_code` | Builds and runs a program, with standard input, arguments and a time limit |
| `test_code` | Runs a file's `test` blocks and reports each one |
| `format_code` | `uni fmt` |

Every page is also a resource, `uni-docs:///learn/optionals/`.

## Use it

With Claude Code, install the plugin from this repository, which includes the server and the
Uni skill:

```
/plugin marketplace add michaelessiet/uni-lang
/plugin install uni@uni-lang
```

Or add the server alone, from a clone of the repository:

```
claude mcp add uni-docs -- node /path/to/uni-lang/mcp/server.mjs
```

Any other MCP client takes the same command:

```json
{
  "mcpServers": {
    "uni-docs": { "command": "node", "args": ["/path/to/uni-lang/mcp/server.mjs"] }
  }
}
```

## Where it gets the docs and the compiler

The docs come from, in order: `UNI_DOCS_INDEX` (a path or URL of a `docs-index.json`, which
the docs site serves at `/docs-index.json`); `website/dist/docs-index.json` once the site is
built; the Markdown in this repository (`website/src/content/docs`, `docs/` and `SPEC.md`);
or `UNI_DOCS_URL`, the address of a docs site.

The compiler tools run `UNI_BIN`, or `uni` on `PATH`, or `compiler/target/release/uni` in this
repository. Without one, the docs tools still work and the compiler tools say how to install
Uni.

`run_code` and `test_code` run the code on your machine, as `uni run` would, in a temporary
folder that is removed afterwards, with a time limit (20 seconds by default, 2 minutes at most).

## Test it

```
node mcp/test.mjs
```

starts the server, speaks the protocol to it as a client does and calls every tool.
