# Uni for Kate and KSyntaxHighlighting

`uni.xml` is a KSyntaxHighlighting definition. It serves Kate, KWrite, KDevelop and
anything else built on KSyntaxHighlighting, and Pandoc, whose highlighter (skylighting)
reads the same format.

## Install

```sh
mkdir -p ~/.local/share/org.kde.syntax-highlighting/syntax
cp uni.xml ~/.local/share/org.kde.syntax-highlighting/syntax/
```

Restart the editor; `.uni` files are then highlighted, with `//` for the comment action,
brace folding and the C-style indenter. For the language server in Kate, add to
Settings, Configure Kate, LSP Client, User Server Settings:

```json
{
    "servers": {
        "uni": {
            "command": ["uni", "lsp"],
            "highlightingModeRegex": "^Uni$"
        }
    }
}
```

With Pandoc: `pandoc --syntax-definition uni.xml doc.md -o doc.html`, and mark code blocks
as `uni`.

## What it marks

Keywords and control flow, `import`, built-in types, type names, constants, function names
where they are declared and called, attributes, numbers by base, characters, comments and
`///` documentation comments, strings with escapes. `{expr}` in a string is highlighted as
code, with nested braces and a format spec. A keyword after a dot or before a colon is a
name. A string ends with its line.

## Test

```sh
python3 test/test_kate.py
```

- Always: the XML is well-formed and its contexts, lists and attributes exist.
- With `xmllint` and `$KATE_XSD` set to KDE's `language.xsd` (in the syntax-highlighting
  repository, `data/schema/`): validation against the schema.
- With `kate-syntax-highlighter` on the PATH (Debian and Ubuntu:
  `libkf5syntaxhighlighting-tools`): the real engine highlights every real `.uni` file and
  the tokens of the shared fixture (`../codemirror/test/fixture.uni`) get the right styles.

All three were run here (KSyntaxHighlighting 5). Not tried: Kate itself, its LSP setting,
and Pandoc.
