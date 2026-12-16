---
title: The Uni skill
description: A skill that teaches AI coding agents the Uni language, its pitfalls and its tools. Install it in Claude Code as a plugin, or copy the folder for other agents.
sidebar:
  order: 2
---

A skill is a folder of instructions an agent loads when a task needs it. The Uni skill
teaches an agent:

- the work loop: write, `uni check --json`, fix, `uni run` or `uni test`, `uni fmt`;
- the language on one page, with a program that uses most of it;
- the rules that trip up models trained on other languages, such as `const` instead of `let`,
  no semicolons, no `+` on strings, and that `[1, 2, 3]` is a fixed array unless typed as a
  `List`;
- where to look things up: the MCP server, this site's Markdown, or the repository.

It has two reference files that the agent reads when it needs them: a
[language reference card](https://github.com/michaelessiet/uni-lang/blob/main/skills/uni/references/language.md)
whose every example compiles, and a
[list of the standard library's modules](https://github.com/michaelessiet/uni-lang/blob/main/skills/uni/references/stdlib.md).

The skill is in the repository at
[`skills/uni/`](https://github.com/michaelessiet/uni-lang/tree/main/skills/uni).

## Claude Code

The uni-lang repository is a Claude Code plugin marketplace. The `uni` plugin brings the
skill and the [MCP server](/agents/mcp/):

```
/plugin marketplace add michaelessiet/uni-lang
/plugin install uni@uni-lang
```

Claude then loads the skill whenever a task involves Uni. To use the skill without the
plugin, copy the folder into your skills:

```sh
git clone https://github.com/michaelessiet/uni-lang
cp -r uni-lang/skills/uni ~/.claude/skills/uni          # for you, in every project
cp -r uni-lang/skills/uni .claude/skills/uni            # or for one project
```

## Other agents

Agents that read the same `SKILL.md` format, such as Codex, Cursor and GitHub Copilot, take
the folder as it is; copy `skills/uni` to the folder your agent reads skills from. For an agent
without skills, put the contents of `SKILL.md` in its instructions, or point it at
[`/llms.txt`](/llms.txt).
