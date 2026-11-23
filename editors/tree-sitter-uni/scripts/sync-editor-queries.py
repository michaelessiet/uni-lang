#!/usr/bin/env python3
"""Writes each editor's highlights.scm from queries/highlights.scm.

The patterns are the same everywhere; only the capture names differ. Run this
after editing queries/highlights.scm:

    python3 scripts/sync-editor-queries.py

The other query files (indents, text objects, ...) differ too much between
editors and are written by hand in each editor's folder.
"""

import re
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
EDITORS = HERE.parent

NEOVIM = {
    "property": "variable.member",
}

HELIX = {
    "keyword.return": "keyword.control.return",
    "keyword.conditional": "keyword.control.conditional",
    "keyword.repeat": "keyword.control.repeat",
    "keyword.import": "keyword.control.import",
    "keyword.coroutine": "keyword.control",
    "keyword.type": "keyword.storage.type",
    "keyword.modifier": "keyword.storage.modifier",
    "function.call": "function",
    "function.method.call": "function.method",
    "property": "variable.other.member",
    "type.definition": "type",
    "boolean": "constant.builtin.boolean",
    "number": "constant.numeric.integer",
    "number.float": "constant.numeric.float",
    "character": "constant.character",
    "string.escape": "constant.character.escape",
    "comment": "comment.line",
    "comment.documentation": "comment.line.documentation",
    "module": "namespace",
}

ZED = {
    "keyword.function": "keyword",
    "keyword.type": "keyword",
    "keyword.import": "keyword",
    "keyword.modifier": "keyword",
    "keyword.return": "keyword",
    "keyword.conditional": "keyword",
    "keyword.repeat": "keyword",
    "keyword.coroutine": "keyword",
    "keyword.operator": "keyword",
    "function.call": "function",
    "function.method.call": "function.method",
    "type.definition": "type",
    "variable.builtin": "variable.special",
    "number.float": "number",
    "character": "string",
    "comment.documentation": "comment.doc",
    "module": "namespace",
}

TARGETS = [
    (
        "neovim/queries/uni/highlights.scm",
        NEOVIM,
        "Neovim capture names (nvim-treesitter). Later patterns win.",
        """
; ---------- Neovim ----------

[
  (comment)
  (doc_comment)
] @spell
""",
    ),
    (
        "helix/queries/uni/highlights.scm",
        HELIX,
        "Helix capture names. Written for Helix 25.07 or newer, where LATER patterns\n"
        "; win. In older releases the first matching pattern wins and this file\n"
        "; would have to be reversed.",
        """
; ---------- Helix ----------

(enum_variant name: (identifier) @type.enum.variant)
""",
    ),
    (
        "zed/languages/uni/highlights.scm",
        ZED,
        "Zed capture names. Later patterns win.",
        """
; ---------- Zed ----------

(enum_variant name: (identifier) @variant)

(interpolation) @embedded
""",
    ),
]


def main():
    source = (HERE / "queries" / "highlights.scm").read_text()
    # Drop the generic header comment (up to the first blank line).
    body = source.split("\n\n", 1)[1]
    for path, names, title, extra in TARGETS:
        text = re.sub(r"@([a-z_.]+)", lambda m: "@" + names.get(m.group(1), m.group(1)), body)
        header = (
            "; Highlights for Uni. " + title + "\n"
            "; GENERATED from editors/tree-sitter-uni/queries/highlights.scm by\n"
            "; editors/tree-sitter-uni/scripts/sync-editor-queries.py. Do not edit.\n\n"
        )
        (EDITORS / path).write_text(header + text.rstrip("\n") + "\n" + extra)
        print("wrote", path)


if __name__ == "__main__":
    main()
