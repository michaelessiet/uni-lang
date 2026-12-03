"""Checks for uni.xml (KSyntaxHighlighting).

    python3 test/test_kate.py

Always: the XML is well-formed and its contexts, lists and attributes refer to
things that exist. With `xmllint` and KDE's schema in $KATE_XSD (language.xsd
from the syntax-highlighting repository, data/schema/): validation against it.
With `kate-syntax-highlighter` on the PATH: the real engine highlights every
real .uni file and gives the tokens of the shared fixture the right styles.
"""

import html
import os
import pathlib
import re
import shutil
import subprocess
import tempfile
import unittest
import xml.etree.ElementTree as ET

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[2]
SYNTAX = HERE.parent / "uni.xml"
FIXTURE_PATH = REPO / "editors" / "codemirror" / "test" / "fixture.uni"
FIXTURE = FIXTURE_PATH.read_text(encoding="utf-8")
HIGHLIGHTER = os.environ.get("KATE_SYNTAX_HIGHLIGHTER") or shutil.which("kate-syntax-highlighter") \
    or shutil.which("ksyntaxhighlighter6")
XSD = os.environ.get("KATE_XSD")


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


class Structure(unittest.TestCase):
    def test_well_formed_and_consistent(self):
        root = ET.parse(SYNTAX).getroot()
        self.assertEqual(root.tag, "language")
        self.assertEqual(root.get("name"), "Uni")
        self.assertEqual(root.get("extensions"), "*.uni")
        contexts = {c.get("name") for c in root.iter("context")}
        lists = {l.get("name") for l in root.iter("list")}
        attributes = {i.get("name") for i in root.iter("itemData")}
        for context in root.iter("context"):
            self.assertIn(context.get("attribute"), attributes)
            for rule in context:
                if rule.get("attribute"):
                    self.assertIn(rule.get("attribute"), attributes, rule.tag)
                target = rule.get("context")
                if target and not target.startswith("#"):
                    self.assertIn(target, contexts, rule.tag)
                if rule.tag == "keyword":
                    self.assertIn(rule.get("String"), lists)
                if rule.tag == "RegExpr":
                    re.compile(rule.get("String"))

    @unittest.skipUnless(XSD and shutil.which("xmllint"), "set $KATE_XSD to KDE's language.xsd (and install xmllint)")
    def test_validates_against_the_kde_schema(self):
        result = subprocess.run(["xmllint", "--noout", "--schema", XSD, str(SYNTAX)], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)


SPAN = re.compile(r'<span style="([^"]*)">(.*?)</span>|([^<]+)', re.S)


@unittest.skipUnless(HIGHLIGHTER, "kate-syntax-highlighter is not installed")
class Engine(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = tempfile.mkdtemp(prefix="uni-kate-")
        syntax = pathlib.Path(cls.data) / "org.kde.syntax-highlighting" / "syntax"
        syntax.mkdir(parents=True)
        shutil.copy(SYNTAX, syntax)
        cls.env = dict(os.environ, XDG_DATA_HOME=cls.data, QT_QPA_PLATFORM="offscreen")
        cls.cells = cls.styled(FIXTURE_PATH)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.data, ignore_errors=True)

    @classmethod
    def styled(cls, path, syntax="Uni"):
        """The file as a list of (character, style) pairs."""
        args = [HIGHLIGHTER, "-f", "html", str(path)] + (["-s", syntax] if syntax else [])
        result = subprocess.run(args, env=cls.env, check=True, capture_output=True)
        page = result.stdout.decode("utf-8")
        body = page[page.index("<pre>") + len("<pre>"):page.rindex("</pre>")]
        cells = []
        for style, inside, outside in SPAN.findall(body):
            text = html.unescape(inside if style else outside)
            cells.extend((ch, style) for ch in text)
        return cells[1:] if cells and cells[0][0] == "\n" else cells

    def style(self, token, context=None):
        context = context or token
        start = FIXTURE.index(context) + context.index(token)
        self.assertEqual("".join(ch for ch, _ in self.cells).rstrip("\n"), FIXTURE.rstrip("\n"))
        styles = {s for _, s in self.cells[start:start + len(token)]}
        self.assertEqual(len(styles), 1, f"{token!r} has several styles")
        return styles.pop()

    def test_found_by_file_name(self):
        page = subprocess.run([HIGHLIGHTER, "-f", "html", str(FIXTURE_PATH)], env=self.env, check=True,
                              capture_output=True).stdout.decode("utf-8")
        self.assertIn("Definition (Uni)", page)

    def test_real_files(self):
        files = uni_files()
        for path in files:
            text = "".join(ch for ch, _ in self.styled(path))
            self.assertEqual(text.rstrip("\n"), path.read_text(encoding="utf-8").rstrip("\n"), str(path))
        print(f"kate-syntax-highlighter highlighted {len(files)} files")

    def test_fixture_styles(self):
        keyword = self.style("fn", "fn main")
        control = self.style("return", "return self")
        string = self.style("has area", '"{shape.name()} has area')
        comment = self.style("// Tricky lines")
        number = self.style("1_000_000")
        function = self.style("main", "fn main")
        plain = self.style("grid", "grid.push")
        self.assertEqual(plain, "")
        # Breeze Light draws keywords and control flow alike (bold).
        self.assertEqual(len({keyword, string, comment, number, function, plain}), 6)
        self.assertNotEqual(control, plain)
        self.assertEqual(self.style("export", "export fn"), self.style("pub", "pub fn"))
        self.assertEqual(self.style("export", "export fn"), keyword)

        self.assertEqual(self.style("struct", "struct Token"), keyword)
        self.assertEqual(self.style("if", "if i % 2"), control)
        self.assertEqual(self.style("print", "print(token"), function)
        for literal in ("3.14e-2", "0xFF_FF", "0b1010"):
            self.assertNotEqual(self.style(literal), plain, literal)
        self.assertEqual(self.style("0", "0..10"), number)
        self.assertEqual(self.style("10", "0..10"), number)
        self.assertNotEqual(self.style("@inline"), plain)
        self.assertNotEqual(self.style("i64", "MAX_SIZE: i64"), plain)

        # A keyword after a dot or before a colon is a name.
        for context in ("type: str", 'type: "name"'):
            self.assertEqual(self.style("type", context), plain, context)
        for context in ("self.type", "token.type"):
            self.assertNotEqual(self.style("type", context), keyword, context)
        self.assertEqual(self.style("any", "fn any(self"), function)
        self.assertEqual(self.style("any", "token.any("), function)

        # Interpolation: the expression is code, the rest is string.
        self.assertEqual(self.style("shape", "{shape.name()}"), plain)
        self.assertEqual(self.style("name", "{shape.name()}"), function)
        self.assertEqual(self.style("if", '"{if grid.len'), control)
        self.assertEqual(self.style("else", '} else { "empty"'), control)
        self.assertEqual(self.style("full", '{ "full" }'), string)
        self.assertEqual(self.style("literal", "\\{literal"), string)
        escape = self.style("\\{", "\\{literal")
        self.assertNotEqual(escape, string)
        self.assertEqual(self.style("\\n", '.2}\\n"'), escape)
        for spec, context in ((":.2", "area():.2}"), (":>8", "{MAX_SIZE:>8}"), (":5", "{MASK:5}"), (":<8.2", "{RATIO:<8.2}")):
            self.assertNotIn(self.style(spec, context), (plain, string), context)
        self.assertEqual(self.style("/tmp/file", 'c"/tmp/file"'), string)
        # The lines after a string are code again.
        self.assertEqual(self.style("const", "const path"), keyword)
        self.assertEqual(self.style("const", "const double"), keyword)

        # C interop: `@export(...)`, `extern struct`, `extern fn(...)` types.
        self.assertEqual(self.style("@export", '@export("lib_scale")'), self.style("@inline"))
        self.assertEqual(self.style("lib_scale", '@export("lib_scale")'), string)
        self.assertEqual(self.style("extern", "extern struct Vec2"), keyword)
        self.assertEqual(self.style("struct", "extern struct Vec2"), keyword)
        self.assertEqual(self.style("extern", "cmp: extern fn"), keyword)
        self.assertEqual(self.style("fn", "cmp: extern fn"), keyword)
        self.assertNotEqual(self.style("i32", "*void): i32"), plain)

        # Implicit members, constructors, modes and method values.
        member = self.style("Center", "align: Center")
        type_name = self.style("Clock", "n: i64): Clock")
        self.assertNotIn(member, (plain, type_name, function))
        for token, context in (("Divider", "        Divider"), ("Stopped", "== Stopped"),
                               ("Info", "[Info, Warning]"), ("Warning", "[Info, Warning]")):
            self.assertEqual(self.style(token, context), member, context)
        self.assertEqual(self.style("Clock", "app: Clock, own"), type_name)
        self.assertEqual(self.style("Window", 'Window("Clock")'), function)
        self.assertEqual(self.style("Seconds", "fn Seconds"), function)
        self.assertEqual(self.style("reset", "Clock.reset"), function)
        self.assertEqual(self.style("on_tick", "c.on_tick("), function)
        self.assertEqual(self.style("mut", "(mut app) =>"), keyword)
        self.assertEqual(self.style("own", "own String): bool"), keyword)
        self.assertEqual(self.style("@state", "@state ticks"), self.style("@inline"))

    def test_types_of_parameters_and_fields_stay_types(self):
        with tempfile.NamedTemporaryFile("w", suffix=".uni", delete=False) as f:
            f.write("fn f(s: Status, n: Note): Status {\n    const a: Align = End\n    return Sent\n}\n"
                    "enum E {\n    Pair(first: Point, second: Point)\n}\n")
        try:
            cells = self.styled(pathlib.Path(f.name))
        finally:
            os.unlink(f.name)
        text = "".join(ch for ch, _ in cells)

        def style(token, nth=0):
            at = -1
            for _ in range(nth + 1):
                at = text.index(token, at + 1)
            return cells[at][1]
        type_name = style("Status")
        for token, nth in (("Note", 0), ("Align", 0), ("Point", 0), ("Point", 1), ("Status", 1)):
            self.assertEqual(style(token, nth), type_name, token)
        self.assertNotEqual(style("End"), type_name)
        self.assertEqual(style("Sent"), style("End"))


if __name__ == "__main__":
    unittest.main()
