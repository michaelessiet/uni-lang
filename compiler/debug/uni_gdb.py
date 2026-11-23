"""How gdb shows Uni values: text as text, lists by their elements, optionals as their value
or None.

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


class Map:
    def __init__(self, value):
        self.value = value

    def to_string(self):
        n = int(self.value["c"]["len"])
        return "%d entr%s" % (n, "y" if n == 1 else "ies")


class Option:
    def __init__(self, value):
        self.value = value

    def to_string(self):
        return self.value["value"] if int(self.value["has"]) else "None"


PRINTERS = [
    (re.compile(r"^uni_(str|String)$"), Text),
    (re.compile(r"^uni_Error$"), Error),
    (re.compile(r"^uni_(List|Slice)_"), List),
    (re.compile(r"^uni_(Map|Set)_"), Map),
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
