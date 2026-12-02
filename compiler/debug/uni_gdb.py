"""How gdb shows Uni values: text as text, lists, maps and sets by their contents, optionals
as their value or None, and an async function's variables, which live in its frame.

    (gdb) source ~/.uni/debug/uni_gdb.py

`uni debugger` writes this file and prints the line to add to ~/.gdbinit.
"""
import re

import gdb


def _text(value, limit=200):
    n = int(value["len"])
    if n <= 0 or int(value["ptr"]) == 0:
        return ""
    data = gdb.selected_inferior().read_memory(int(value["ptr"]), min(n, limit))
    return bytes(data).decode("utf-8", "replace") + ("..." if n > limit else "")


class Text:
    def __init__(self, value):
        self.value = value

    def to_string(self):
        return _text(self.value)

    def display_hint(self):
        return "string"


class Error:
    def __init__(self, value):
        self.value = value

    def to_string(self):
        return 'Error("%s")' % _text(self.value["message"])


class List:
    def __init__(self, value):
        self.value = value

    def to_string(self):
        n = int(self.value["len"])
        return "%d item%s" % (n, "" if n == 1 else "s")

    def children(self):
        ptr = self.value["ptr"]
        for i in range(max(0, min(int(self.value["len"]), 10000))):
            yield "[%d]" % i, (ptr + i).dereference()

    def display_hint(self):
        return "array"


def _entries(value):
    """The numbers of a map's or set's live entries, in the order they were added: removed
    ones leave a hash of 0."""
    core = value["c"]
    hashes = core["hashes"]
    for e in range(max(0, min(int(core["used"]), 10000))):
        if int(hashes) != 0 and int((hashes + e).dereference()) != 0:
            yield e


class Map:
    def __init__(self, value):
        self.value = value

    def to_string(self):
        n = int(self.value["c"]["len"])
        return "%d entr%s" % (n, "y" if n == 1 else "ies")

    def children(self):
        keys, vals = self.value["keys"], self.value["vals"]
        for e in _entries(self.value):
            yield "k%d" % e, (keys + e).dereference()
            yield "v%d" % e, (vals + e).dereference()

    def display_hint(self):
        return "map"


class Set:
    def __init__(self, value):
        self.value = value

    def to_string(self):
        n = int(self.value["c"]["len"])
        return "%d item%s" % (n, "" if n == 1 else "s")

    def children(self):
        keys = self.value["keys"]
        for i, e in enumerate(_entries(self.value)):
            yield "[%d]" % i, (keys + e).dereference()

    def display_hint(self):
        return "array"


class Frame:
    """An async function keeps its variables in a frame, `F` in the generated code, rather
    than on the stack: `print *F` shows them, without the task's own fields and the
    compiler's temporaries."""

    def __init__(self, value):
        self.value = value

    def to_string(self):
        return "async frame"

    def children(self):
        for f in self.value.type.strip_typedefs().fields():
            if f.name and f.name not in ("hdr", "result") and not f.name.startswith("_"):
                yield f.name, self.value[f.name]


class Option:
    def __init__(self, value):
        self.value = value

    def to_string(self):
        return self.value["value"] if int(self.value["has"]) else "None"


PRINTERS = [
    (re.compile(r"^uni_(str|String)$"), Text),
    (re.compile(r"^uni_Error$"), Error),
    (re.compile(r"^uni_(List|Slice)_"), List),
    (re.compile(r"^uni_Map_"), Map),
    (re.compile(r"^uni_Set_"), Set),
    (re.compile(r"^uni_frame_"), Frame),
    (re.compile(r"^uni_Opt_"), Option),
]


def lookup(value):
    name = value.type.strip_typedefs().tag or value.type.name
    if not name:
        return None
    for pattern, printer in PRINTERS:
        if pattern.match(name):
            return printer(value)
    return None


gdb.pretty_printers.append(lookup)
