---
title: Uni for AI agents
description: Everything an AI coding agent needs to write correct Uni - llms.txt, Markdown pages, the Uni skill, the MCP server and the compiler's JSON output.
sidebar:
  order: 1
  label: Overview
---

Uni is designed to be easy for AI models to read and write, and this site is built so an
agent can learn it quickly and check its own work. Uni is young, so models have seen little
of it in training: give your agent one of the tools below rather than letting it guess from
other languages.

## Pick what fits your agent

| You use | Give it |
|---|---|
| Claude Code | The [plugin](/agents/skill/#claude-code): the Uni skill and the MCP server in one install |
| Another agent that reads skills (Codex, Cursor, Copilot and others) | The [skill folder](/agents/skill/) |
| Any MCP client | The [MCP server](/agents/mcp/): docs search, the std API, and `check`, `run`, `test`, `fmt` |
| A chat model or a one-off prompt | [`/llms.txt`](/llms.txt) or [`/llms-full.txt`](/llms-full.txt), or a page's Markdown |
| A project of your own | An [`AGENTS.md`](/agents/agents-md/) that tells agents how to work in it |

## The docs, for machines

- **[`/llms.txt`](/llms.txt)** lists every page with a one-line description, following
  [llmstxt.org](https://llmstxt.org).
- **[`/llms-full.txt`](/llms-full.txt)** is the whole site in one Markdown file, and
  [`/llms-small.txt`](/llms-small.txt) a shorter one. Smaller sets cover one part each, such as
  the standard library; `/llms.txt` lists them.
- **Every page as Markdown**: add `.md` to its address, as in
  [`/learn/optionals.md`](/learn/optionals.md). Each page also has **Copy page as Markdown**
  and **View as Markdown** under its title. Runnable examples come with the output they print.
- **[`/std-api.json`](/std-api.json)**: every standard library module, item and signature.
- **[`/errors.json`](/errors.json)**: every compiler error code with its explanation.
- **[`/docs-index.json`](/docs-index.json)**: every page's title, description and Markdown in
  one file, which the MCP server uses.

More in [Docs for machines](/agents/llms-txt/).

## The compiler, for agents

The `uni` command is built to be driven by tools as well as people:

- `uni check --json` prints each error as one JSON line, with its code, position and
  machine-applicable fixes. `uni fix` applies the safe ones.
- `uni explain E0303` explains any error with a wrong and a right example.
- `uni test --format json` reports each test as JSON.
- `uni doc --format json` writes a project's API as JSON.

See [The compiler for agents](/agents/compiler/).

## A good loop for an agent

1. Read the [first lessons](/learn/) or search the docs before writing Uni.
2. Write the code.
3. `uni check --json`, then fix every error; `uni explain` any code that is unclear.
4. `uni run` or `uni test`, then `uni fmt`.
