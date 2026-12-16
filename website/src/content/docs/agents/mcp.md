---
title: The MCP server
description: An MCP server that gives AI agents the Uni docs, the standard library API and the compiler - search, read, check, run, test and format.
sidebar:
  order: 3
---

The `uni-docs` server speaks the [Model Context Protocol](https://modelcontextprotocol.io),
so any MCP client (Claude Code, Claude Desktop, Cursor, VS Code, Zed and others) can give its
model the Uni docs and compiler. It needs Node 18 or later and nothing else.

## Tools

| Tool | What it does |
|---|---|
| `search_docs` | Searches every page: lessons, guides, the language reference, the standard library, tools and error codes |
| `read_doc` | Reads a page as Markdown, by path (`/std/json/`) or URL |
| `list_docs` | Lists pages, or one section's pages |
| `std_api` | The standard library's modules, items and signatures |
| `explain_error` | What an error code means, with a wrong and a right example |
| `check_code` | Type-checks code: diagnostics as JSON with machine-applicable fixes |
| `run_code` | Builds and runs a program, with standard input, arguments and a time limit |
| `test_code` | Runs a file's `test` blocks and reports each one |
| `format_code` | Formats code in the standard style |

Every page is also a resource, such as `uni-docs:///learn/optionals/`. The compiler tools
run the `uni` command on your machine, so [install Uni](/start/install/) for them; the docs
tools work without it.

## Install

With Claude Code, the [plugin](/agents/skill/#claude-code) installs the server and the skill
together. To add the server alone, clone the repository and run:

```sh
git clone https://github.com/michaelessiet/uni-lang
claude mcp add uni-docs -- node "$PWD/uni-lang/mcp/server.mjs"
```

For other clients, add it to the client's MCP settings:

```json
{
  "mcpServers": {
    "uni-docs": {
      "command": "node",
      "args": ["/path/to/uni-lang/mcp/server.mjs"]
    }
  }
}
```

## Settings

| Variable | Use |
|---|---|
| `UNI_BIN` | The `uni` executable, when it is not on `PATH` |
| `UNI_DOCS_INDEX` | A `docs-index.json` file or URL to read the docs from |
| `UNI_DOCS_URL` | The address of a Uni docs site, used when the server is not in a clone of the repository |

From a clone, the server reads the docs from the repository itself, so it always matches the
compiler you build there.

`run_code` and `test_code` run code on your machine, as `uni run` does, in a temporary folder
that is removed afterwards, with a time limit of 20 seconds by default and 2 minutes at most.
