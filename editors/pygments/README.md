# Uni for Pygments

`pygments_uni` is a Pygments lexer for Uni, as an installable package. Its alias is `uni`,
its file pattern `*.uni`, its MIME type `text/x-uni`.

Pygments is what colours code in Sphinx, MkDocs and Material for MkDocs (through
`pymdownx.highlight`), Jupyter, LaTeX `minted`, and `pygmentize`. Chroma (Hugo, Gitea) does
not read Pygments lexers: port this one, or see `../rouge` for the same rules in Rouge.

## Install

```sh
pip install /path/to/uni-lang/editors/pygments
pygmentize -l uni main.uni
```

Once installed, Pygments finds the lexer by name through its entry point. In Markdown and
reStructuredText:

````
```uni
fn main() { print("hello") }
```
````

```rst
.. code-block:: uni

   fn main() { print("hello") }
```

In LaTeX: `\begin{minted}{uni}` with `-shell-escape`. Without installing, a lexer file can
be named directly: `pygmentize -l pygments_uni/__init__.py:UniLexer -x main.uni`.

## What it marks

Keywords (declarations and `import` apart), built-in types, class and constant names,
function names where they are declared and called, attributes, numbers by base,
characters, comments, strings with escapes. `{` `}` and the format spec of an interpolation
are `String.Interpol`; the expression between them is lexed as code, with nested braces.
A keyword after a dot is `Name.Attribute` or `Name.Function`; before a colon it is `Name`.

## Test

```sh
python -m venv .venv && . .venv/bin/activate
pip install .
python -m unittest discover -s tests -v
```

lexes every real `.uni` file with no `Error` token and no string running past its line,
checks token types on the shared fixture (`../codemirror/test/fixture.uni`), and checks
that Pygments finds the lexer by name, file name and MIME type (this needs the package
installed).
