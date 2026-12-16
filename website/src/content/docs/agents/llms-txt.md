---
title: Docs for machines
description: llms.txt, llms-full.txt, Markdown for every page, and JSON for the standard library and error codes.
sidebar:
  order: 4
---

Every page of this site exists in forms that are easy for programs and language models to
read.

## llms.txt

[`/llms.txt`](/llms.txt) follows the [llms.txt](https://llmstxt.org) convention: a short
description of Uni, the facts a model most needs, and a list of every page with its
description. Start an agent there.

| File | Holds |
|---|---|
| [`/llms.txt`](/llms.txt) | An index of the site |
| [`/llms-full.txt`](/llms-full.txt) | The whole site as one Markdown file |
| [`/llms-small.txt`](/llms-small.txt) | The site with less detail, for smaller context windows |
| `/_llms-txt/*.txt` | One part of the site each (Learn Uni, the language reference, the standard library, tools and errors), listed in `/llms.txt` |

## Markdown for each page

Add `.md` to a page's address for its Markdown: [`/std/json.md`](/std/json.md),
[`/learn/errors.md`](/learn/errors.md). The home page is [`/index.md`](/index.md). Each page's
Markdown starts with its title and description, and each runnable example is followed by the
output it prints, recorded when the site was built.

Under each page's title, **Copy page as Markdown** puts that Markdown on the clipboard, ready
to paste into a chat.

## JSON

| File | Holds |
|---|---|
| [`/std-api.json`](/std-api.json) | Every standard library module with its items: kind, name, signature, documentation, and the fields and methods of types. Made by `uni doc --std --format json` |
| [`/errors.json`](/errors.json) | Every error code with a one-line summary and the full explanation from `uni explain` |
| [`/docs-index.json`](/docs-index.json) | Every page: URL, title, description, section and Markdown |

The same data comes from the compiler offline: `uni doc --std --format json -o DIR` and
`uni explain`.
