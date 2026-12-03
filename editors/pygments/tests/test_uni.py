"""Tests for the Uni Pygments lexer. Run: python -m unittest discover -s tests -v"""

import pathlib
import unittest

from pygments import highlight
from pygments.formatters import HtmlFormatter
from pygments.lexers import find_lexer_class_by_name, get_lexer_for_filename, get_lexer_for_mimetype
from pygments.token import (
    Comment, Error, Keyword, Name, Number, Punctuation, String,
)

from pygments_uni import UniLexer

REPO = pathlib.Path(__file__).resolve().parents[3]
FIXTURE = (REPO / "editors" / "codemirror" / "test" / "fixture.uni").read_text(encoding="utf-8")


def uni_files():
    files = []
    for folder in ("examples", "compiler/std", "compiler/tests/programs", "docs/proposals/ui"):
        for path in sorted((REPO / folder).rglob("*.uni")):
            if "errors" not in path.parts and "draft" not in path.parts:
                files.append(path)
    # The conformance programs; one with a `.expected` is meant not to compile.
    for path in sorted((REPO / "compiler" / "tests" / "conformance").glob("*.uni")):
        if not path.with_suffix(".expected").exists():
            files.append(path)
    return files


def tokens_of(text):
    return list(UniLexer().get_tokens_unprocessed(text))


TOKENS = tokens_of(FIXTURE)


def token_at(token, context=None):
    """The type of the token that holds `token` where it appears in `context`."""
    context = context or token
    start = FIXTURE.index(context) + context.index(token)
    for index, kind, value in TOKENS:
        if index <= start and index + len(value) >= start + len(token):
            return kind
    raise AssertionError(f"{token!r} is split over several tokens")


class RealFiles(unittest.TestCase):
    def test_no_error_tokens(self):
        files = uni_files()
        self.assertGreaterEqual(len(files), 90)
        for path in files:
            text = path.read_text(encoding="utf-8")
            tokens = tokens_of(text)
            errors = [(i, v) for i, kind, v in tokens if kind is Error]
            self.assertEqual(errors, [], str(path))
            self.assertEqual("".join(v for _, _, v in tokens), text, str(path))
        print(f"lexed {len(files)} files with no Error tokens")

    def test_strings_end_on_their_line(self):
        # After every line the lexer is back in code: no string runs on, except a multi-line one.
        for path in uni_files():
            text = path.read_text(encoding="utf-8")
            for index, kind, value in tokens_of(text):
                if kind in String and kind is not String.Char and kind is not String.Heredoc:
                    self.assertNotIn("\n", value, str(path))


class MultiLine(unittest.TestCase):
    def test_runs_to_its_closing_quotes(self):
        text = 'const s = """\n    say "hi" to {name}\n    """\nconst after = 1\n'
        tokens = tokens_of(text)
        kinds = {value: kind for _, kind, value in tokens}
        self.assertIs(kinds["name"], Name)
        self.assertEqual([k for _, k, v in tokens if v == "const"], [Keyword.Declaration] * 2)
        heredoc = "".join(v for _, k, v in tokens if k is String.Heredoc)
        self.assertIn('say "hi" to ', heredoc)


class Fixture(unittest.TestCase):
    def test_no_error_tokens(self):
        self.assertEqual([t for t in TOKENS if t[1] is Error], [])

    def test_keywords_types_functions(self):
        self.assertIs(token_at("fn", "fn main"), Keyword.Declaration)
        self.assertIs(token_at("return", "return self"), Keyword)
        self.assertIs(token_at("export", "export fn"), token_at("pub", "pub fn"))
        self.assertIs(token_at("export", "export fn"), Keyword)
        self.assertIs(token_at("test", 'test "tokens'), Keyword.Declaration)
        self.assertIs(token_at("import", "import util"), Keyword.Namespace)
        self.assertIs(token_at("link", 'link "m"'), Keyword.Namespace)
        self.assertIs(token_at("util", "import util"), Name.Namespace)
        self.assertIs(token_at("main", "fn main"), Name.Function)
        self.assertIs(token_at("print", "print(token"), Name.Function)
        self.assertIs(token_at("i64", "MAX_SIZE: i64"), Keyword.Type)
        self.assertIs(token_at("Token", "struct Token"), Name.Class)
        self.assertIs(token_at("Shape", "T: Shape"), Name.Class)
        self.assertIs(token_at("MAX_SIZE", "const MAX_SIZE"), Name.Constant)
        self.assertIs(token_at("None", "= None"), Keyword.Constant)
        self.assertIs(token_at("true", "assert true"), Keyword.Constant)
        self.assertIs(token_at("self", "self.type"), Name.Builtin.Pseudo)

    def test_keyword_as_member_name(self):
        self.assertIs(token_at("type", "type: str"), Name)
        self.assertIs(token_at("type", "self.type"), Name.Attribute)
        self.assertIs(token_at("type", 'type: "name"'), Name)
        self.assertIs(token_at("type", "token.type"), Name.Attribute)
        self.assertIs(token_at("any", "fn any(self"), Name.Function)
        self.assertIs(token_at("any", "token.any("), Name.Function)

    def test_strings_interpolation_escapes(self):
        self.assertIs(token_at("has area", '"{shape.name()} has area'), String.Double)
        self.assertIs(token_at("{", "{shape.name()}"), String.Interpol)
        self.assertIs(token_at("shape", "{shape.name()}"), Name)
        self.assertIs(token_at("name", "{shape.name()}"), Name.Function)
        self.assertIs(token_at(":.2", "area():.2}"), String.Interpol)
        self.assertIs(token_at("\\n", '.2}\\n"'), String.Escape)
        self.assertIs(token_at("if", '"{if grid.len'), Keyword)
        self.assertIs(token_at("full", '{ "full" }'), String.Double)
        self.assertIs(token_at("else", '} else { "empty"'), Keyword)
        self.assertIs(token_at("\\{", "\\{literal"), String.Escape)
        self.assertIs(token_at("literal", "\\{literal"), String.Double)
        self.assertIs(token_at(":>8", "{MAX_SIZE:>8}"), String.Interpol)
        self.assertIs(token_at(":5", "{MASK:5}"), String.Interpol)
        self.assertIs(token_at(":<8.2", "{RATIO:<8.2}"), String.Interpol)
        self.assertIs(token_at("const", "const path"), Keyword.Declaration)
        self.assertIs(token_at("/tmp/file", 'c"/tmp/file"'), String.Double)
        self.assertIs(token_at("'\\n'", "letter = '\\n'"), String.Char)
        self.assertIs(token_at("'\"'", "quote = '\"'"), String.Char)
        self.assertIs(token_at("const", "const double"), Keyword.Declaration)

    def test_comments_numbers_attributes(self):
        self.assertIs(token_at("// Tricky lines"), Comment.Single)
        self.assertIs(token_at("1_000_000"), Number.Integer)
        self.assertIs(token_at("0xFF_FF"), Number.Hex)
        self.assertIs(token_at("0b1010"), Number.Bin)
        self.assertIs(token_at("0o17"), Number.Oct)
        self.assertIs(token_at("3.14e-2"), Number.Float)
        self.assertIs(token_at("0", "0..10"), Number.Integer)
        self.assertIs(token_at("10", "0..10"), Number.Integer)
        self.assertIs(token_at("@inline"), Name.Decorator)
        self.assertIs(token_at("{", "fn main() {"), Punctuation)

    def test_c_interop(self):
        self.assertIs(token_at("@export", '@export("lib_scale")'), Name.Decorator)
        self.assertIs(token_at("lib_scale", '@export("lib_scale")'), String.Double)
        self.assertIs(token_at("extern", "extern struct Vec2"), Keyword.Declaration)
        self.assertIs(token_at("Vec2", "extern struct Vec2"), Name.Class)
        self.assertIs(token_at("extern", "cmp: extern fn"), Keyword.Declaration)
        self.assertIs(token_at("fn", "cmp: extern fn"), Keyword.Declaration)
        self.assertIs(token_at("i32", "*void): i32"), Keyword.Type)
        self.assertIs(token_at("CGRect", "c.CGRect {"), Name.Class)


class NewSyntax(unittest.TestCase):
    """Children blocks, implicit members, constructors, modes, method values, field calls."""

    def test_children_blocks_implicit_members_constructors(self):
        self.assertIs(token_at("Seconds", "fn Seconds"), Name.Function)
        self.assertIs(token_at("Window", 'Window("Clock")'), Name.Class)
        self.assertIs(token_at("Center", "align: Center"), Name.Constant)
        self.assertIs(token_at("Divider", "        Divider"), Name.Constant)
        self.assertIs(token_at("Stopped", "== Stopped"), Name.Constant)
        self.assertIs(token_at("Info", "[Info, Warning]"), Name.Constant)
        self.assertIs(token_at("Warning", "[Info, Warning]"), Name.Constant)
        self.assertIs(token_at("plus", ".plus(Millis"), Name.Function)
        self.assertIs(token_at("Clock", "n: i64): Clock"), Name.Class)

    def test_types_of_parameters_and_fields_stay_types(self):
        text = (
            "fn f(s: Status, n: Note): Status {\n    const a: Align = End\n    return Sent\n}\n"
            "enum E {\n    Pair(first: Point, second: Point)\n}\n"
            "const g = (mut s: Counter, own t: String) => s.name = t\n"
        )
        kinds = {}
        for _, kind, value in tokens_of(text):
            kinds.setdefault(value, kind)
        for name in ("Status", "Note", "Align", "Point", "Counter"):
            self.assertIs(kinds[name], Name.Class, name)
        self.assertIs(kinds["End"], Name.Constant)
        self.assertIs(kinds["Sent"], Name.Constant)
        self.assertEqual([k for _, k, v in tokens_of(text) if v == "Point"], [Name.Class, Name.Class])

    def test_modes_method_values_field_calls_attributes(self):
        self.assertIs(token_at("@state", "@state ticks"), Name.Decorator)
        self.assertIs(token_at("mut", "fn(mut Clock, own"), Keyword)
        self.assertIs(token_at("own", "own String): bool"), Keyword)
        self.assertIs(token_at("mut", "(mut app) =>"), Keyword)
        self.assertIs(token_at("own", "own why"), Keyword)
        self.assertIs(token_at("reset", "Clock.reset"), Name.Function)
        self.assertIs(token_at("on_tick", "c.on_tick("), Name.Function)


class Registration(unittest.TestCase):
    """Needs the package installed (`pip install -e .`): Pygments finds the lexer by entry point."""

    def test_found_by_name_filename_and_mimetype(self):
        self.assertIs(find_lexer_class_by_name("uni"), UniLexer)
        self.assertIsInstance(get_lexer_for_filename("main.uni"), UniLexer)
        self.assertIsInstance(get_lexer_for_mimetype("text/x-uni"), UniLexer)

    def test_html_output(self):
        html = highlight('fn main() { print("hi {name}") }', UniLexer(), HtmlFormatter())
        self.assertIn('<span class="kd">fn</span>', html)
        self.assertIn('<span class="si">{</span>', html)


if __name__ == "__main__":
    unittest.main()
