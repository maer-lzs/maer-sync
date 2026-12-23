# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""A strict reader for the part of YAML the workflows of this repository use.

It reads block and flow mappings and lists, plain, quoted and block text, and
comments, and gives back dicts, lists and strings; every value stays text. What
it does not read, it refuses with line and form instead of guessing: anchors,
aliases, merge keys, tags, explicit keys, directives, a second document, a key
given twice, tabs as indentation. A fence over what this reader returns can
therefore not pass over a form it has not seen.
"""
import re


class Unreadable(Exception):
    """A form this reader refuses, with the line it stands on."""

    def __init__(self, line, form):
        super().__init__(f"{line}: {form}")
        self.line, self.form = line, form


ESCAPES = {"0": "\0", "a": "\a", "b": "\b", "t": "\t", "n": "\n", "v": "\v", "f": "\f", "r": "\r",
           "e": "\x1b", " ": " ", '"': '"', "/": "/", "\\": "\\", "\t": "\t"}
FORMS = {"&": "anchor", "*": "alias", "!": "tag", "|": "block text", ">": "block text"}
BLOCK_HEAD = re.compile(r"[|>](?:[-+]?([1-9])?|([1-9])[-+])(?:[ \t]+#.*|[ \t]*)$")
KEY_END = re.compile(r":(?=[ \t]|$)")
COMMENT = re.compile(r"(?:^|[ \t])#")


class _Reader:
    def __init__(self, text):
        text = text.replace("\r\n", "\n")
        for n, line in enumerate(text.split("\n"), 1):
            if re.search("[\r\x85\u2028\u2029\ufeff]", line):
                raise Unreadable(n, "an unusual line break")
        self.lines, self.i = text.split("\n"), 0

    def fail(self, form, i=None):
        raise Unreadable((self.i if i is None else i) + 1, form)

    def peek(self):
        """(indentation, content) of the next line that carries YAML, or None."""
        while self.i < len(self.lines):
            line = self.lines[self.i]
            content = line.lstrip(" ")
            if content.strip() and not content.lstrip("\t").startswith("#"):
                if content[0] == "\t":
                    self.fail("a tab as indentation")
                if line.startswith(("---", "...", "%")):
                    self.fail("a directive or a second document")
                return len(line) - len(content), content
            self.i += 1
        return None

    def document(self):
        first = next((n for n, line in enumerate(self.lines) if line.strip() and not line.lstrip().startswith("#")), None)
        if first is not None and re.fullmatch(r"---[ \t]*(#.*)?", self.lines[first]):
            self.lines[first] = ""
        node = self.node(-1) if self.peek() else ""
        if self.peek():
            self.fail("a line that belongs nowhere")
        return node

    # --- block context
    def node(self, parent):
        """The node that starts on the next line, deeper than parent."""
        indent, content = self.peek()
        if content == "-" or content.startswith(("- ", "-\t")):
            return self.sequence(indent)
        if self.split_key(content):
            return self.mapping(indent)
        return self.value(content, parent)

    def sequence(self, indent):
        items = []
        while (at := self.peek()) and at[0] == indent and (at[1] == "-" or at[1].startswith(("- ", "-\t"))):
            rest = at[1][1:]
            if rest.lstrip(" ").startswith("\t"):
                self.fail("a tab as indentation")
            if not rest.strip() or rest.lstrip().startswith("#"):
                self.i += 1
                below = self.peek()
                items.append(self.node(indent) if below and below[0] > indent else "")
            else:
                # The item starts on this line: read on as if the dash were a space.
                self.lines[self.i] = " " * (indent + 1) + rest
                items.append(self.node(indent))
        self.closed(indent)
        return items

    def mapping(self, indent):
        found = {}
        while (at := self.peek()) and at[0] == indent:
            split = self.split_key(at[1])
            if not split:
                break
            key, rest = split
            if key in found:
                self.fail("a key given twice")
            if not rest or rest.startswith("#"):
                self.i += 1
                below = self.peek()
                deeper = below and (below[0] > indent or below[0] == indent and re.match(r"-([ \t]|$)", below[1]))
                found[key] = self.node(indent) if deeper else ""
            else:
                if re.match(r"-([ \t]|$)", rest):
                    self.fail("a list on the line of its key")
                found[key] = self.value(rest, indent)
        self.closed(indent)
        return found

    def closed(self, indent):
        at = self.peek()
        if at and at[0] > indent:
            self.fail("a line that belongs nowhere")

    def split_key(self, content):
        """(key, rest) when this line starts with a key, else None."""
        if re.match(r"\?([ \t]|$)", content):
            self.fail("explicit key")
        if content[0] in "\"'":
            quoted = self.quoted(content, 0, [self.i])
            if quoted is None:
                return None
            key, end = quoted
            rest = content[end:].lstrip(" \t")
            return (key, rest[1:].strip()) if KEY_END.match(rest) else None
        if content[0] in FORMS and content[0] not in "|>":
            self.fail(FORMS[content[0]])
        if content[0] in "[{":
            return None
        comment = COMMENT.search(content)
        end = KEY_END.search(content[:comment.start()] if comment else content)
        if not end:
            return None
        key = content[:end.start()].rstrip()
        if key == "<<":
            self.fail("merge key")
        if not key or key[0] in "|>,]}%@`":
            self.fail("a key that starts with an indicator")
        return key, content[end.end():].strip()

    def value(self, text, parent):
        """The value that starts with text at the end of the current line; the
        lines that belong to it are deeper than parent."""
        first = text[0]
        if first in "|>":
            return self.block_text(text, parent)
        if first in FORMS:
            self.fail(FORMS[first])
        if first in "\"'[{":
            return self.flow(text, parent)
        if first in ",]}%@`":
            self.fail("a value that starts with an indicator")
        return self.plain(text, parent)

    def block_text(self, head, parent):
        match = BLOCK_HEAD.match(head)
        if not match:
            self.fail("the head of a block text")
        given = match.group(1) or match.group(2)
        depth = max(parent, 0) + int(given) if given else None
        self.i += 1
        out = []
        while self.i < len(self.lines):
            line = self.lines[self.i]
            indent = len(line) - len(line.lstrip(" "))
            if line.strip(" "):
                if depth is None and indent > parent:
                    depth = indent
                    if any(len(blank) > depth for blank in out):
                        self.fail("a block text that starts with a deeper blank line")
                if depth is None or indent < depth:
                    break
            out.append(line[depth:] if depth else line)
            self.i += 1
        at = self.peek()
        if at and at[0] > parent:
            self.fail("a line that belongs nowhere")
        body = "\n".join(out).rstrip("\n")
        return body + "\n" if body else ""

    def plain(self, text, parent):
        parts = []
        while True:
            comment = COMMENT.search(text)
            part = (text[:comment.start()] if comment else text).strip()
            if KEY_END.search(part):
                self.fail("a colon inside plain text")
            parts.append(part)
            self.i += 1
            behind = self.i
            at = self.peek()
            if not at or at[0] <= parent:
                return " ".join(parts)
            if comment or any(line.strip() for line in self.lines[behind:self.i]):
                self.fail("plain text that goes on after a comment")
            text = at[1]

    # --- quoted text and flow collections, which may run over several lines
    def flow(self, text, parent):
        """The quoted text or flow collection that starts the rest of this line."""
        start = self.i
        stream, starts = text, [0]
        for line in self.lines[start + 1:]:
            starts.append(len(stream) + 1)
            stream += "\n" + line
        self.starts, self.stream, self.start = starts, stream, start
        node, end = self.flow_node(0)
        last = max(k for k, s in enumerate(starts) if s <= max(end - 1, 0))
        for k in range(1, last + 1):
            line = self.lines[start + k]
            if line.strip() and len(line) - len(line.lstrip(" ")) <= parent:
                self.fail("a line that is not deep enough", start + k)
        stop = stream.find("\n", end)
        rest = stream[end:stop if stop >= 0 else len(stream)]
        self.i = start + last
        if rest.strip() and not COMMENT.match(rest):
            self.fail("text behind a quoted text or a flow collection")
        self.i += 1
        if (at := self.peek()) and at[0] > parent:
            self.fail("a line that belongs nowhere")
        return node

    def flow_fail(self, pos, form):
        self.fail(form, self.start + max(k for k, s in enumerate(self.starts) if s <= pos))

    def blank(self, pos):
        """The next position that is neither white space nor comment."""
        s = self.stream
        while pos < len(s):
            if s[pos] in " \t\n":
                pos += 1
            elif s[pos] == "#" and (pos == 0 or s[pos - 1] in " \t\n"):
                end = s.find("\n", pos)
                pos = end if end >= 0 else len(s)
            else:
                return pos
        self.flow_fail(len(s), "a flow collection without its end")

    def flow_node(self, pos):
        s = self.stream
        pos = self.blank(pos)
        c = s[pos]
        if c in "\"'":
            quoted = self.quoted(s, pos, None)
            if quoted is None:
                self.flow_fail(pos, "a quoted text without its end")
            return quoted
        if c == "{":
            return self.flow_map(pos + 1)
        if c == "[":
            return self.flow_list(pos + 1)
        if c in FORMS:
            self.flow_fail(pos, FORMS[c])
        if re.match(r"\?[ \t\n,\[\]{}]", s[pos:pos + 2]):
            self.flow_fail(pos, "explicit key")
        if c in ",]}%@`#" or re.match(r"-[ \t\n,\[\]{}]", s[pos:pos + 2]):
            self.flow_fail(pos, "a value that starts with an indicator")
        end = re.compile(r"[,\[\]{}]|:(?=[ \t\n,\[\]{}]|$)|(?<=[ \t\n])#").search(s, pos)
        if not end:
            self.flow_fail(pos, "a flow collection without its end")
        if s[end.start()] == "#" and s[self.blank(end.start())] not in ",]}:":
            self.flow_fail(pos, "plain text that goes on after a comment")
        text = " ".join(s[pos:end.start()].split())
        if text == "<<":
            self.flow_fail(pos, "merge key")
        return text, end.start()

    def pair(self, pos):
        """A node, and the value behind it when a colon follows, else None."""
        key, end = self.flow_node(pos)
        quoted = self.stream[end - 1] in "\"'"
        pos = self.blank(end)
        if self.stream[pos] != ":" or not (quoted or re.match(r":([ \t\n,\[\]{}]|$)", self.stream[pos:pos + 2])):
            return key, None, pos
        if not isinstance(key, str):
            self.flow_fail(pos, "a collection as a key")
        after = self.blank(pos + 1)
        if self.stream[after] in ",]}":
            return key, "", after
        value, end = self.flow_node(after)
        return key, value, self.blank(end)

    def flow_map(self, pos):
        found = {}
        while self.stream[pos := self.blank(pos)] != "}":
            at = pos
            key, value, pos = self.pair(pos)
            if not isinstance(key, str):
                self.flow_fail(at, "a collection as a key")
            if key in found:
                self.flow_fail(at, "a key given twice")
            found[key] = "" if value is None else value
            pos = self.more(pos, "}")
        return found, pos + 1

    def flow_list(self, pos):
        items = []
        while self.stream[pos := self.blank(pos)] != "]":
            key, value, pos = self.pair(pos)
            items.append(key if value is None else {key: value})
            pos = self.more(pos, "]")
        return items, pos + 1

    def more(self, pos, close):
        if self.stream[pos] == ",":
            return pos + 1
        if self.stream[pos] != close:
            self.flow_fail(pos, "a comma is missing")
        return pos

    def quoted(self, s, pos, line):
        """(text, position behind it) of the quoted text at pos, or None when
        it does not end in s. A line break in it folds to a space."""
        quote, out, start = s[pos], [], pos
        pos += 1
        where = (lambda form: self.fail(form)) if line else (lambda form: self.flow_fail(start, form))
        while pos < len(s):
            c = s[pos]
            if quote == "'" and s[pos:pos + 2] == "''":
                out.append("'")
                pos += 2
            elif c == quote:
                return "".join(out), pos + 1
            elif quote == '"' and c == "\\":
                kind = s[pos + 1:pos + 2]
                size = {"x": 2, "u": 4, "U": 8}.get(kind)
                if size:
                    digits = s[pos + 2:pos + 2 + size]
                    if not re.fullmatch("[0-9A-Fa-f]{%d}" % size, digits) or int(digits, 16) > 0x10FFFF:
                        where("an escape this reader does not know")
                    out.append(chr(int(digits, 16)))
                    pos += 2 + size
                elif kind == "\n":
                    pos = pos + 2 + len(s[pos + 2:]) - len(s[pos + 2:].lstrip(" \t"))
                elif kind in ESCAPES:
                    out.append(ESCAPES[kind])
                    pos += 2
                else:
                    where("an escape this reader does not know")
            elif c == "\n":
                while out and out[-1] in (" ", "\t"):
                    out.pop()
                breaks = 0
                while pos < len(s) and s[pos] in " \t\n":
                    breaks += s[pos] == "\n"
                    pos += 1
                out.append("\n" * (breaks - 1) or " ")
            else:
                out.append(c)
                pos += 1
        return None


def read(text):
    """The document in text as dicts, lists and strings, or Unreadable."""
    return _Reader(text).document()
