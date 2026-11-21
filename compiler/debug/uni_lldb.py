"""How lldb shows Uni values: text as text, lists and maps by their contents, optionals as
their value or None.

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
    n = value.GetChildMemberWithName("c").GetChildMemberWithName("len").GetValueAsSigned()
    return "%d entr%s" % (n, "y" if n == 1 else "ies")


def option_summary(value, _dict):
    value = value.GetNonSyntheticValue()
    if not value.GetChildMemberWithName("has").GetValueAsUnsigned():
        return "None"
    inner = value.GetChildMemberWithName("value")
    return inner.GetSummary() or inner.GetValue() or "Some"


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
    add('type summary add -w uni -x "^uni_(Map|Set)_" -F uni_lldb.map_summary')
    add('type summary add -w uni -x "^uni_Opt_" -F uni_lldb.option_summary')
    add('type synthetic add -w uni -x "^uni_Opt_" -l uni_lldb.OptionChildren')
    add("type category enable uni")
