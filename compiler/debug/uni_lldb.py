"""How lldb shows Uni values: text as text, lists and maps by their contents, optionals as
their value or None, and an async function's variables, which live in its frame.

    (lldb) command script import ~/.uni/debug/uni_lldb.py

`uni debugger` writes this file and prints the line to add to ~/.lldbinit.
"""
import lldb


def _text(value, limit=200):
    n = value.GetChildMemberWithName("len").GetValueAsSigned()
    ptr = value.GetChildMemberWithName("ptr").GetValueAsUnsigned()
    if n <= 0 or ptr == 0:
        return '""'
    error = lldb.SBError()
    data = value.GetProcess().ReadMemory(ptr, min(n, limit), error)
    if not error.Success():
        return "<unreadable>"
    shown = bytes(data).decode("utf-8", "replace").replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")
    return '"%s"%s' % (shown, "..." if n > limit else "")


def text_summary(value, _dict):
    return _text(value)


def list_summary(value, _dict):
    # The value arrives with its elements as children; the length is a field of the real one.
    n = value.GetNonSyntheticValue().GetChildMemberWithName("len").GetValueAsSigned()
    return "%d item%s" % (n, "" if n == 1 else "s")


def map_summary(value, _dict):
    value = value.GetNonSyntheticValue()
    n = value.GetChildMemberWithName("c").GetChildMemberWithName("len").GetValueAsSigned()
    if (value.GetType().GetName() or "").startswith("uni_Set_"):
        return "%d item%s" % (n, "" if n == 1 else "s")
    return "%d entr%s" % (n, "y" if n == 1 else "ies")


def _short(value):
    """A value on one line: its summary or value, or a struct's fields in parentheses."""
    shown = value.GetSummary() or value.GetValue()
    if shown is not None:
        return shown
    n = value.GetNumChildren()
    if n == 0:
        return "{}"
    parts = []
    for i in range(min(n, 8)):
        child = value.GetChildAtIndex(i)
        parts.append("%s = %s" % (child.GetName(), child.GetSummary() or child.GetValue() or "{...}"))
    return "(%s%s)" % (", ".join(parts), ", ..." if n > 8 else "")


def option_summary(value, _dict):
    value = value.GetNonSyntheticValue()
    if not value.GetChildMemberWithName("has").GetValueAsUnsigned():
        return "None"
    inner = value.GetChildMemberWithName("value")
    shown = inner.GetSummary() or inner.GetValue()
    return shown if shown is not None else "Some%s" % _short(inner)


def error_summary(value, _dict):
    return "Error(%s)" % _text(value.GetChildMemberWithName("message"))


class ListChildren:
    """The elements of a List, a slice or text split into parts."""

    def __init__(self, value, _dict):
        self.value = value
        self.update()

    def update(self):
        self.count = max(0, min(self.value.GetChildMemberWithName("len").GetValueAsSigned(), 10000))
        self.ptr = self.value.GetChildMemberWithName("ptr")
        self.elem = self.ptr.GetType().GetPointeeType()
        return False

    def num_children(self):
        return self.count

    def has_children(self):
        return self.count > 0

    def get_child_index(self, name):
        try:
            return int(name.strip("[]"))
        except ValueError:
            return -1

    def get_child_at_index(self, i):
        if i < 0 or i >= self.count:
            return None
        return self.ptr.CreateChildAtOffset("[%d]" % i, i * self.elem.GetByteSize(), self.elem)


class MapChildren:
    """The entries of a Map, named by their keys, in the order they were added; the items of
    a Set. Removed entries leave holes, marked by a hash of 0, which are skipped."""

    def __init__(self, value, _dict):
        self.value = value
        self.update()

    def update(self):
        self.entries = []
        core = self.value.GetChildMemberWithName("c")
        used = max(0, min(core.GetChildMemberWithName("used").GetValueAsSigned(), 10000))
        hashes = core.GetChildMemberWithName("hashes")
        keys = self.value.GetChildMemberWithName("keys")
        vals = self.value.GetChildMemberWithName("vals")
        ktype = keys.GetType().GetPointeeType()
        vtype = vals.GetType().GetPointeeType()
        is_set = vtype.GetName() == "void" or vtype.GetByteSize() == 0
        process = self.value.GetProcess()
        base = hashes.GetValueAsUnsigned()
        error = lldb.SBError()
        for e in range(used):
            h = process.ReadUnsignedFromMemory(base + 8 * e, 8, error) if base else 0
            if not error.Success() or h == 0:
                continue
            if is_set:
                self.entries.append(("[%d]" % len(self.entries), keys, e * ktype.GetByteSize(), ktype))
            else:
                key = keys.CreateChildAtOffset("key", e * ktype.GetByteSize(), ktype)
                name = "[%s]" % (key.GetSummary() or key.GetValue() or e)
                self.entries.append((name, vals, e * vtype.GetByteSize(), vtype))
        return False

    def num_children(self):
        return len(self.entries)

    def has_children(self):
        return len(self.entries) > 0

    def get_child_index(self, name):
        for i, entry in enumerate(self.entries):
            if entry[0] == name:
                return i
        return -1

    def get_child_at_index(self, i):
        if i < 0 or i >= len(self.entries):
            return None
        name, ptr, offset, t = self.entries[i]
        return ptr.CreateChildAtOffset(name, offset, t)


def _locals_of(frame_struct):
    """The fields of an async function's frame that are its Uni variables: not the task
    header, the result, or the compiler's temporaries (which start with `_`)."""
    out = []
    for i in range(frame_struct.GetNumChildren()):
        child = frame_struct.GetChildAtIndex(i)
        name = child.GetName() or ""
        if name in ("hdr", "result") or name.startswith("_"):
            continue
        out.append(child)
    return out


class FrameChildren:
    """An async function keeps its variables in a frame, `F` in the generated code, rather
    than on the stack: `frame variable *F` (or `F` opened in an editor's variables view)
    shows them."""

    def __init__(self, value, _dict):
        self.value = value
        self.update()

    def update(self):
        self.children = _locals_of(self.value.GetNonSyntheticValue())
        return False

    def num_children(self):
        return len(self.children)

    def has_children(self):
        return len(self.children) > 0

    def get_child_index(self, name):
        for i, c in enumerate(self.children):
            if c.GetName() == name:
                return i
        return -1

    def get_child_at_index(self, i):
        return self.children[i] if 0 <= i < len(self.children) else None


class OptionChildren:
    def __init__(self, value, _dict):
        self.value = value

    def update(self):
        return False

    def num_children(self):
        return 1 if self.value.GetChildMemberWithName("has").GetValueAsUnsigned() else 0

    def has_children(self):
        return self.num_children() > 0

    def get_child_index(self, name):
        return 0 if name == "value" else -1

    def get_child_at_index(self, i):
        return self.value.GetChildMemberWithName("value") if i == 0 and self.num_children() else None


def __lldb_init_module(debugger, _dict):
    add = debugger.HandleCommand
    add("type summary add -w uni -F uni_lldb.text_summary uni_str uni_String")
    add("type summary add -w uni -F uni_lldb.error_summary uni_Error")
    add('type summary add -w uni -e -x "^uni_(List|Slice)_" -F uni_lldb.list_summary')
    add('type synthetic add -w uni -x "^uni_(List|Slice)_" -l uni_lldb.ListChildren')
    add('type summary add -w uni -e -x "^uni_(Map|Set)_" -F uni_lldb.map_summary')
    add('type synthetic add -w uni -x "^uni_(Map|Set)_" -l uni_lldb.MapChildren')
    add('type synthetic add -w uni -x "^(struct )?uni_frame_" -l uni_lldb.FrameChildren')
    add('type summary add -w uni -x "^uni_Opt_" -F uni_lldb.option_summary')
    add('type synthetic add -w uni -x "^uni_Opt_" -l uni_lldb.OptionChildren')
    add("type category enable uni")
