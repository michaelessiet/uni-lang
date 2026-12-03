"""Pygments lexer for the Uni programming language."""

from pygments.lexer import RegexLexer, bygroups, include, words
from pygments.token import (
    Comment, Keyword, Name, Number, Operator, Punctuation, String, Text, Whitespace,
)

__all__ = ["UniLexer"]
__version__ = "0.1.0"

KEYWORDS = (
    "any", "as", "assert", "async", "await", "break", "continue", "defer", "else", "export", "for",
    "if", "implements", "in", "match", "mut", "own", "pub", "return", "shared", "unsafe",
    "weak", "while",
)
DECLARATIONS = ("const", "enum", "extern", "fn", "interface", "struct", "test", "type", "var")
ALL_KEYWORDS = KEYWORDS + DECLARATIONS + ("import", "void")
BUILTIN_TYPES = (
    "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool", "char", "str",
    "String", "void", "List", "Map", "Set", "Box", "Result", "Task", "Mutex", "Channel",
    "Error", "Arena",
)

ESCAPE = r"\\(?:u\{[0-9a-fA-F]*\}|.)"
FORMAT_SPEC = r":(?=[<>.x\d])(?:[<>]\d+|\d*)(?:\.\d+)?x?(?=\})"
# A PascalCase name that is a variant or a constructor where it stands alone:
# not ALL_CAPS (a constant), nor a name with a meaning of its own.
MEMBER = (
    r"(?!(?:None|Some|Ok|Err|" + "|".join(t for t in BUILTIN_TYPES if t[0].isupper()) + r")\b)"
    r"[A-Z](?![A-Z0-9_]*\b)\w*"
)
VALUE_END = r"(?=[ \t]*(?:$|[}),]|//))"


class UniLexer(RegexLexer):
    """Lexer for Uni source code."""

    name = "Uni"
    aliases = ["uni"]
    filenames = ["*.uni"]
    mimetypes = ["text/x-uni"]

    tokens = {
        "root": [
            include("code"),
            (r"[{}]", Punctuation),
        ],
        "code": [
            (r"^([ \t]*)(" + MEMBER + r")(?=[ \t]*(?://[^\n]*)?$)", bygroups(Whitespace, Name.Constant)),
            (r"\n", Whitespace),
            (r"[ \t\r]+", Whitespace),
            (r"//[^\n]*", Comment.Single),
            (r'c"', String.Double, "cstring"),
            (r'"""', String.Heredoc, "multiline"),
            (r'"', String.Double, "string"),
            (r"'(?:[^'\\\n]|\\(?:u\{[0-9a-fA-F]*\}|.))'", String.Char),
            (r"0[xX][0-9a-fA-F_]+", Number.Hex),
            (r"0[bB][01_]+", Number.Bin),
            (r"0[oO][0-7_]+", Number.Oct),
            (r"\d[\d_]*\.\d[\d_]*(?:[eE][+-]?\d+)?", Number.Float),
            (r"\d[\d_]*[eE][+-]?\d+", Number.Float),
            (r"\d[\d_]*", Number.Integer),
            (r"@[A-Za-z_]\w*", Name.Decorator),
            # A name after a dot or before a colon is never a keyword:
            # `token.type`, `items.any(f)`, `Token { type: "x" }`.
            (r"\.\.=?", Operator),
            (r"(\.)([a-z_]\w*)(?=\()", bygroups(Punctuation, Name.Function)),
            (r"(\.)([a-z_]\w*)", bygroups(Punctuation, Name.Attribute)),
            (r"(\.)(\d+)", bygroups(Punctuation, Number.Integer)),
            (words(ALL_KEYWORDS, prefix=r"\b", suffix=r"\b(?=[ \t]*:)"), Name),
            # A variant or constructor written without its type where a value goes
            # (implicit members): `return Sent`, `== Sending`, `= End`, `=> Other`,
            # `align: Center` and `[Info, Warning]`. A line of a children block that
            # is a name alone is the first rule of this state.
            (r"(return)([ \t]+)(" + MEMBER + r")" + VALUE_END, bygroups(Keyword, Whitespace, Name.Constant)),
            (r"(==|!=)([ \t]*)(" + MEMBER + r")(?=[ \t]*(?:$|[{}),&|]|//))",
             bygroups(Operator, Whitespace, Name.Constant)),
            (r"(=>)([ \t]*)(" + MEMBER + r")(?=[ \t]*(?:$|[,}]|//))", bygroups(Operator, Whitespace, Name.Constant)),
            (r"(=)([ \t]*)(" + MEMBER + r")" + VALUE_END, bygroups(Operator, Whitespace, Name.Constant)),
            (r"([a-z_]\w*)([ \t]*)(:)([ \t]*)(" + MEMBER + r")(?=[ \t]*[,)])",
             bygroups(Name, Whitespace, Punctuation, Whitespace, Name.Constant)),
            (r"\[(?=(?:[ \t]*[A-Z]\w*[ \t]*,)+[ \t]*[A-Z]\w*[ \t]*,?[ \t]*\])", Punctuation, "member-list"),
            # `(mut s: Counter, own t: String) =>`: a closure's parameters.
            (r"\((?=[^()\n]*\)[ \t]*=>)", Punctuation, "params"),
            # A function's parameters, and an enum's variants' fields: `name: Type`
            # there is a type, not a named argument.
            (r"(fn)(\s+)([A-Za-z_]\w*)", bygroups(Keyword.Declaration, Whitespace, Name.Function), "signature"),
            (r"(enum)(\s+)([A-Z]\w*)", bygroups(Keyword.Declaration, Whitespace, Name.Class), "enum-head"),
            # `Counter.increment`: a method of a type used as a value.
            (r"([A-Z]\w*)(\.)([a-z_]\w*)(?![ \t]*\()", bygroups(Name.Class, Punctuation, Name.Function)),
            (r"(struct|enum|interface|type)(\s+)([A-Z]\w*)",
             bygroups(Keyword.Declaration, Whitespace, Name.Class)),
            (r"(import)(\s+)((?:pkg|c)\b(?=\s+[\w\"]))?",
             bygroups(Keyword.Namespace, Whitespace, Keyword.Namespace), "import"),
            (words(DECLARATIONS, prefix=r"\b", suffix=r"\b"), Keyword.Declaration),
            (words(KEYWORDS, prefix=r"\b", suffix=r"\b"), Keyword),
            (words(("true", "false", "null", "None"), prefix=r"\b", suffix=r"\b"), Keyword.Constant),
            (r"\bself\b", Name.Builtin.Pseudo),
            (words(BUILTIN_TYPES, prefix=r"\b", suffix=r"\b"), Keyword.Type),
            (words(("Some", "Ok", "Err"), prefix=r"\b", suffix=r"\b"), Name.Builtin),
            (r"[A-Z][A-Z0-9_]+\b", Name.Constant),
            (r"[A-Z]\w*", Name.Class),
            (r"[a-z_]\w*(?=\()", Name.Function),
            (r"[a-z_]\w*", Name),
            (r"=>|\?\?|&&|\|\||<<=?|[+\-*]%|[-+*/%&|^!=<>]=?|[~?]", Operator),
            (r"[()\[\],.:;@]", Punctuation),
        ],
        "signature": [
            (r"\(", Punctuation, ("#pop", "params")),
            (r"(?=[{=])", Text, "#pop"),
            include("code"),
        ],
        "params": [
            (r"\)", Punctuation, "#pop"),
            (r"\(", Punctuation, "#push"),
            (r"\{", Punctuation, "block"),
            (r"[a-z_]\w*(?=[ \t]*:)", Name),
            include("code"),
        ],
        "enum-head": [
            (r"\{", Punctuation, ("#pop", "enum-body")),
            include("code"),
        ],
        "enum-body": [
            (r"\}", Punctuation, "#pop"),
            (r"\{", Punctuation, "block"),
            (r"\(", Punctuation, "params"),
            include("code"),
        ],
        "block": [
            (r"\}", Punctuation, "#pop"),
            (r"\{", Punctuation, "#push"),
            include("code"),
        ],
        "member-list": [
            (r"\]", Punctuation, "#pop"),
            (r"[ \t]+", Whitespace),
            (r",", Punctuation),
            (words(("None",), prefix=r"\b", suffix=r"\b"), Keyword.Constant),
            (words(BUILTIN_TYPES, prefix=r"\b", suffix=r"\b"), Keyword.Type),
            (r"[A-Z][A-Z0-9_]+\b", Name.Constant),
            (r"[A-Z]\w*", Name.Constant),
        ],
        "import": [
            (r"[ \t]+", Whitespace),
            (r"(link|as)\b", Keyword.Namespace),
            (r'"', String.Double, "string"),
            (r"[a-z_]\w*", Name.Namespace),
            (r"\.(?=\{)", Punctuation, ("#pop", "import-list")),
            (r"\.", Punctuation),
            (r"[A-Z]\w*", Name.Class),
            (r"", Text, "#pop"),
        ],
        "import-list": [
            (r"\{", Punctuation),
            (r"\}", Punctuation, "#pop"),
            (r"\s+", Whitespace),
            (r"as\b", Keyword.Namespace),
            (r"[A-Z][A-Z0-9_]+\b", Name.Constant),
            (r"[A-Z]\w*", Name.Class),
            (r"[a-z_]\w*", Name),
            (r",", Punctuation),
            (r"", Text, "#pop"),
        ],
        "string": [
            (r'"', String.Double, "#pop"),
            (ESCAPE, String.Escape),
            (r"\{", String.Interpol, "interpolation"),
            (r'[^"\\{\n]+', String.Double),
            (r"\}", String.Double),
            # A string never runs past its line.
            (r"\n", Whitespace, "#pop"),
            (r"\\", String.Double),
        ],
        # A multi-line string runs to the next three quotes; `"` and `""` are text.
        "multiline": [
            (r'"""', String.Heredoc, "#pop"),
            (ESCAPE, String.Escape),
            (r"\{", String.Interpol, "interpolation"),
            (r'[^"\\{}]+', String.Heredoc),
            (r'["}\\]', String.Heredoc),
        ],
        "cstring": [
            (r'"', String.Double, "#pop"),
            (ESCAPE, String.Escape),
            (r'[^"\\\n]+', String.Double),
            (r"\n", Whitespace, "#pop"),
            (r"\\", String.Double),
        ],
        # The expression of "{expr}" or "{expr:spec}". Braces inside it pair
        # up: "{if ok { "yes" } else { "no" }}".
        "interpolation": [
            (r"\}", String.Interpol, "#pop"),
            (FORMAT_SPEC, String.Interpol),
            (r"\{", Punctuation, "braces"),
            (r"\n", Whitespace, "#pop:2"),
            include("code"),
        ],
        "braces": [
            (r"\}", Punctuation, "#pop"),
            (r"\{", Punctuation, "#push"),
            (r"\n", Whitespace, "#pop"),
            include("code"),
        ],
    }
