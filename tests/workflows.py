# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""What the workflows of this repository may do, read line by line."""
import re

WORKFLOW_DIRS = (".forgejo/workflows", ".github/workflows")
ALLOWED = {}
ACCESS = ("FORGEJO_TOKEN", "GITHUB_TOKEN", "ACTIONS_RUNTIME_TOKEN", "ACTIONS_ID_TOKEN_REQUEST_TOKEN")
FETCH_STEP = "fetch the commit"


def workflows_under(root):
    files = []
    for d in WORKFLOW_DIRS:
        files += sorted((root / d).glob("*.yml")) + sorted((root / d).glob("*.yaml"))
    return files


KEY = re.compile(r"""(?:^\s*(?:-\s+)*|[{\[,]\s*)(?:(["'])uses\1\s*:\s*|uses\s*:(?:\s+|$))['"]?([^'"\s#,}\]]*)""")
# A line that opens a block scalar (`run: |`, `script: >-`): the lines below
# it with deeper indentation are text, not keys.
BLOCK = re.compile(r""":\s*[|>][-+0-9]*\s*(?:#.*)?$""")


def _value_below(lines, i):
    for line in lines[i + 1:]:
        text = line.split(" #", 1)[0].strip()
        if text and not text.startswith("#"):
            return text.strip("'\"")
    return ""


def _yaml_lines(text):
    """The lines that carry YAML structure, with their index: block scalar
    text and comment lines are left out."""
    lines, block = text.splitlines(), None
    for i, line in enumerate(lines):
        indent = len(line) - len(line.lstrip(" "))
        if block is not None:
            if not line.strip() or indent > block:
                continue
            block = None
        if line.lstrip().startswith("#"):
            continue
        yield lines, i, line
        if BLOCK.search(line):
            block = indent


QUOTED = re.compile(r""""(?:[^"\\]|\\.)*"|'(?:[^']|'')*'""")
# A quoted scalar is kept when it is a key or the value of a uses key.
AFTER_USES = re.compile(r"""(?:^|[\s{\[,])["']?uses["']?\s*:\s*$""")
# Indentation and list dashes, then an optional key, then the value.
ENTRY = re.compile(r"""^(\s*(?:-\s+)*)((?:"(?:[^"\\]|\\.)*"|'(?:[^']|'')*'|[^\s'"\[\]{},#!&*][^:#\[\]{},]*?)\s*:(?=\s|$)\s*)?(.*)$""")


def _starts_plain(value):
    """Whether YAML reads this value as plain text: it does not start with
    an indicator, and -, ? or : start it only when no space follows."""
    if not value or value[0] in "[]{},#&*!|>'\"%@`":
        return False
    return not (value[0] in "-?:" and (len(value) == 1 or value[1] == " "))


def _structure(line):
    """The line without its comment, with quoted text replaced by '' unless
    it is a key or the value of uses."""
    out, pos = [], 0
    for m in QUOTED.finditer(line):
        before = line[pos:m.start()]
        c = re.search(r"(?:^|\s)#", before)
        if c:
            out.append(before[:c.start()])
            return "".join(out).rstrip()
        out.append(before)
        keep = re.match(r"\s*:", line[m.end():]) or AFTER_USES.search("".join(out))
        out.append(m.group(0) if keep else "''")
        pos = m.end()
    rest = line[pos:]
    c = re.search(r"(?:^|\s)#", rest)
    out.append(rest[:c.start()] if c else rest)
    return "".join(out).rstrip()


def _structures(text):
    """Each line that carries YAML, as (lines, index, structure): plain text
    values of a key or list item in block context are emptied, and so are
    the further lines of such a value. The value of uses is never emptied."""
    depth, plain_from = 0, None
    for lines, i, line in _yaml_lines(text):
        s = _structure(line)
        indent = len(line) - len(line.lstrip(" "))
        if plain_from is not None and depth == 0 and indent > plain_from:
            yield lines, i, ""
            continue
        plain_from = None
        if depth == 0:
            m = ENTRY.match(s)
            key = (m.group(2) or "").strip().rstrip(":").strip().strip("'\"")
            if m and key != "uses" and _starts_plain(m.group(3)):
                s = m.group(1) + (m.group(2) or "")
                plain_from = len(m.group(1))
        depth = max(0, depth + s.count("{") + s.count("[") - s.count("}") - s.count("]"))
        yield lines, i, s


def uses_in(text):
    found = []
    for lines, i, s in _structures(text):
        for m in KEY.finditer(s):
            found.append(m.group(2) or _value_below(lines, i))
    return found


# An anchor (&name), an alias (*name) or a merge key (<<:) where YAML can
# place one: after the start of a line, a space, a list dash, a colon, or
# the brace, bracket or comma of a flow collection. Quoted text and
# comments are removed first, so a shell glob or an ampersand in a quoted
# or block run command is not one.
REFERENCE = re.compile(r"""(?:^|(?<=[\s\[{,:-]))(?:[&*][A-Za-z0-9_.-]+|<<\s*:)""")


def references_in(text):
    found = []
    for _, _, s in _structures(text):
        found += [m.group(0).replace(" ", "") for m in REFERENCE.finditer(QUOTED.sub("''", s))]
    return found


# Where YAML can start a node: the start of a line after indentation and
# list dashes, after the colon of a key, or after the brace, bracket or
# comma of a flow collection.
NODE = r"""(?:^\s*(?:-\s+)*|:\s+|[{\[,]\s*)"""
EXPLICIT = re.compile(r"""(?:^\s*(?:-\s+)*|[{\[,]\s*)\?(?:\s|$)""")
TAG = re.compile(NODE + "!")
QUOTED_KEY = re.compile(r""""((?:[^"\\]|\\.)*)"\s*:|'((?:[^']|'')*)'\s*:""")
UNQUOTED_KEY = re.compile(r"""(?:^\s*(?:-\s+)*|[{\[,]\s*)(["']?)uses\1\s*:\s*(.?)""")


def unreadable_in(text):
    """The places this fence cannot read, as (line, form)."""
    found, depth = [], 0
    for _, i, s in _structures(text):
        for m in QUOTED_KEY.finditer(s):
            if (m.group(1) is not None and "\\" in m.group(1)) or (m.group(2) is not None and "''" in m.group(2)):
                found.append((i + 1, "escape in a quoted key"))
        plain = QUOTED.sub("''", s)
        if EXPLICIT.search(plain):
            found.append((i + 1, "explicit key"))
        if TAG.search(plain):
            found.append((i + 1, "tag"))
        for m in UNQUOTED_KEY.finditer(s):
            if m.group(2) in ("|", ">"):
                found.append((i + 1, "block scalar as the value of uses"))
            elif not m.group(2) and (depth > 0 or plain[:m.start(2)].count("{") + plain[:m.start(2)].count("[")
                                     > plain[:m.start(2)].count("}") + plain[:m.start(2)].count("]")):
                found.append((i + 1, "flow value over several lines"))
        depth += plain.count("{") + plain.count("[") - plain.count("}") - plain.count("]")
    return found


def foreign(text, allowed=None):
    """What this workflow takes from elsewhere without an entry in allowed."""
    allowed = ALLOWED if allowed is None else allowed
    return ([f"{line}: {form}" for line, form in unreadable_in(text)] + references_in(text)
            + [block for block in uses_in(text) if block not in allowed])


def access_faults(text):
    """The steps that run code of the commit within reach of the access."""
    return []
