"""Checks for Uni.sublime-syntax.

    python test/test_syntax.py

Always: the YAML structure (PyYAML), and that every pattern compiles under
Oniguruma when the `onigurumacffi` package is installed. With `bat` on the
PATH (or in $BAT): the syntax is compiled by syntect, every real .uni file is
highlighted, and tokens of the shared fixture get the colours they should.
With syntect's `syntest` on the PATH (or in $SYNTEST; build it with
`cargo install syntect --example syntest`): the scope assertions of
test/syntax_test_uni.uni, which Sublime Text's own test runner reads too.
"""

import os
import pathlib
import re
import shutil
import subprocess
import tempfile
import unittest

import yaml

try:
    import onigurumacffi
except ImportError:
    onigurumacffi = None

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[2]
SYNTAX = HERE.parent / "Uni.sublime-syntax"
FIXTURE_PATH = REPO / "editors" / "codemirror" / "test" / "fixture.uni"
FIXTURE = FIXTURE_PATH.read_text(encoding="utf-8")
BAT = os.environ.get("BAT") or shutil.which("bat") or shutil.which("batcat")
SYNTEST = os.environ.get("SYNTEST") or shutil.which("syntest")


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


def load():
    return yaml.safe_load(SYNTAX.read_text(encoding="utf-8"))


def expand(pattern, variables):
    for _ in range(5):
        pattern = re.sub(r"\{\{(\w+)\}\}", lambda m: variables[m.group(1)], pattern)
    return pattern


def rules(syntax):
    """Every rule of every context, anonymous pushed contexts included."""
    def walk(context, name):
        for rule in context:
            yield name, rule
            for key in ("push", "set"):
                target = rule.get(key)
                if isinstance(target, list) and target and isinstance(target[0], dict):
                    yield from walk(target, name + "/" + key)
    for name, context in syntax["contexts"].items():
        yield from walk(context, name)


class Structure(unittest.TestCase):
    def test_header(self):
        text = SYNTAX.read_text(encoding="utf-8")
        self.assertTrue(text.startswith("%YAML 1.2\n---\n"))
        syntax = load()
        self.assertEqual(syntax["name"], "Uni")
        self.assertEqual(syntax["scope"], "source.uni")
        self.assertEqual(syntax["file_extensions"], ["uni"])
        self.assertIn("main", syntax["contexts"])

    def test_references_and_keys(self):
        syntax = load()
        contexts = syntax["contexts"]
        allowed = {"match", "scope", "captures", "push", "set", "pop", "include", "meta_scope",
                   "meta_content_scope", "clear_scopes"}
        for name, rule in rules(syntax):
            self.assertLessEqual(set(rule), allowed, f"{name}: {rule}")
            for key in ("include", "push", "set"):
                target = rule.get(key)
                for ref in ([target] if isinstance(target, str) else
                            [t for t in target if isinstance(t, str)] if isinstance(target, list) else []):
                    self.assertIn(ref, contexts, f"{name}: {key}: {ref}")
            for key in ("scope", "meta_scope"):
                for scope in str(rule.get(key, "")).split():
                    self.assertRegex(scope, r"^[a-z][a-z0-9.\-]*\.uni$", f"{name}: {rule}")
            for scope in (rule.get("captures") or {}).values():
                self.assertRegex(scope, r"\.uni$", f"{name}: {rule}")

    @unittest.skipUnless(onigurumacffi, "onigurumacffi is not installed")
    def test_patterns_compile_under_oniguruma(self):
        syntax = load()
        count = 0
        for name, rule in rules(syntax):
            if "match" in rule:
                pattern = expand(str(rule["match"]), syntax["variables"])
                try:
                    onigurumacffi.compile(pattern)
                except Exception as error:  # noqa: BLE001
                    self.fail(f"{name}: {pattern!r}: {error}")
                count += 1
        print(f"{count} patterns compile under Oniguruma")


ANSI = re.compile(r"\x1b\[([0-9;]*)m")


def coloured(text):
    """bat's output as a list of (character, colour) pairs."""
    out, colour, pos = [], "", 0
    for match in ANSI.finditer(text):
        out.extend((ch, colour) for ch in text[pos:match.start()])
        codes = match.group(1)
        colour = "" if codes in ("", "0") else codes
        pos = match.end()
    out.extend((ch, colour) for ch in text[pos:])
    return out


@unittest.skipUnless(BAT, "bat is not installed (set $BAT or put it on the PATH)")
class Bat(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.config = tempfile.mkdtemp(prefix="uni-bat-")
        syntaxes = pathlib.Path(cls.config) / "config" / "syntaxes"
        syntaxes.mkdir(parents=True)
        shutil.copy(SYNTAX, syntaxes)
        cls.env = dict(os.environ, BAT_CONFIG_DIR=str(syntaxes.parent),
                       BAT_CACHE_PATH=str(pathlib.Path(cls.config) / "cache"))
        subprocess.run([BAT, "cache", "--build"], env=cls.env, check=True, capture_output=True)
        cls.cells = coloured(cls.bat(FIXTURE_PATH))

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.config, ignore_errors=True)

    @classmethod
    def bat(cls, path):
        result = subprocess.run(
            [BAT, "--color=always", "--style=plain", "--paging=never", "--theme=Monokai Extended", str(path)],
            env=cls.env, check=True, capture_output=True)
        return result.stdout.decode("utf-8")

    def colour(self, token, context=None):
        context = context or token
        start = FIXTURE.index(context) + context.index(token)
        self.assertEqual("".join(ch for ch, _ in self.cells), FIXTURE)
        colours = {c for _, c in self.cells[start:start + len(token)]}
        self.assertEqual(len(colours), 1, f"{token!r} has several colours")
        return colours.pop()

    def test_language_is_listed(self):
        listing = subprocess.run([BAT, "--list-languages"], env=self.env, check=True, capture_output=True)
        self.assertRegex(listing.stdout.decode(), r"(?m)^Uni:uni$|^Uni\s.*uni")

    def test_real_files(self):
        files = uni_files()
        for path in files:
            plain = ANSI.sub("", self.bat(path))
            self.assertEqual(plain, path.read_text(encoding="utf-8"), str(path))
        print(f"bat highlighted {len(files)} files")

    def test_fixture_colours(self):
        keyword = self.colour("fn", "fn main")
        string = self.colour("has area", '"{shape.name()} has area')
        comment = self.colour("// Tricky lines")
        number = self.colour("1_000_000")
        plain = self.colour("grid", "grid.push")
        self.assertEqual(len({keyword, string, comment, number, plain}), 5)

        self.assertEqual(self.colour("return", "return self"), keyword)
        self.assertEqual(self.colour("export", "export fn"), self.colour("pub", "pub fn"))
        self.assertEqual(self.colour("0xFF_FF"), number)
        self.assertEqual(self.colour("3.14e-2"), number)
        self.assertEqual(self.colour("0", "0..10"), number)
        self.assertEqual(self.colour("10", "0..10"), number)

        # A keyword after a dot or before a colon is a name.
        for context in ("type: str", "self.type", 'type: "name"', "token.type"):
            self.assertNotEqual(self.colour("type", context), keyword, context)
        function = self.colour("main", "fn main")
        self.assertNotEqual(function, keyword)
        self.assertEqual(self.colour("any", "fn any(self"), function)
        self.assertNotEqual(self.colour("any", "token.any("), keyword)

        # Interpolation: the expression is code, the rest is string.
        self.assertEqual(self.colour("shape", "{shape.name()}"), plain)
        self.assertEqual(self.colour("if", '"{if grid.len'), keyword)
        self.assertEqual(self.colour("else", '} else { "empty"'), keyword)
        self.assertEqual(self.colour("full", '{ "full" }'), string)
        self.assertEqual(self.colour("literal", "\\{literal"), string)
        self.assertNotEqual(self.colour("\\{", "\\{literal"), string)
        self.assertNotEqual(self.colour("\\n", '.2}\\n"'), string)
        self.assertEqual(self.colour("/tmp/file", 'c"/tmp/file"'), string)
        self.assertEqual(self.colour("'\"'", "quote = '\"'"), string)
        # The lines after a string are code again.
        self.assertEqual(self.colour("const", "const path"), self.colour("const", "const MAX_SIZE"))
        self.assertEqual(self.colour("const", "const double"), self.colour("const", "const MAX_SIZE"))

        # C interop: `@export(...)`, `extern struct`, `extern fn(...)` types.
        self.assertEqual(self.colour("@export", '@export("lib_scale")'), self.colour("@inline"))
        self.assertEqual(self.colour("lib_scale", '@export("lib_scale")'), string)
        self.assertEqual(self.colour("extern", "extern struct Vec2"), keyword)
        self.assertEqual(self.colour("extern", "cmp: extern fn"), keyword)
        self.assertEqual(self.colour("fn", "cmp: extern fn"), keyword)

        # Implicit members, constructors, modes and method values.
        member = self.colour("Center", "align: Center")
        type_name = self.colour("Clock", "n: i64): Clock")
        self.assertNotEqual(member, type_name)
        self.assertNotEqual(member, plain)
        for token, context in (("Divider", "        Divider"), ("Stopped", "== Stopped"),
                               ("Info", "[Info, Warning]"), ("Warning", "[Info, Warning]")):
            self.assertEqual(self.colour(token, context), member, context)
        self.assertEqual(self.colour("Clock", "app: Clock, own"), type_name)
        self.assertEqual(self.colour("mut", "(mut app) =>"), self.colour("mut", "mut out"))
        self.assertEqual(self.colour("own", "own String): bool"), self.colour("mut", "mut out"))
        self.assertEqual(self.colour("@state", "@state ticks"), self.colour("@inline"))
        self.assertEqual(self.colour("Seconds", "fn Seconds"), function)


@unittest.skipUnless(SYNTEST, "syntect's syntest is not installed (set $SYNTEST or put it on the PATH)")
class Syntest(unittest.TestCase):
    def test_scope_assertions(self):
        with tempfile.TemporaryDirectory(prefix="uni-syntest-") as root:
            package = pathlib.Path(root) / "Packages" / "Uni"
            package.mkdir(parents=True)
            shutil.copy(SYNTAX, package)
            result = subprocess.run([SYNTEST, str(HERE / "syntax_test_uni.uni"), "Packages"],
                                    cwd=root, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertRegex(result.stdout, r"Success\(\d+\)")
        print(re.search(r"Success\((\d+)\)", result.stdout).expand(r"syntest: \1 scope assertions pass"))


if __name__ == "__main__":
    unittest.main()
