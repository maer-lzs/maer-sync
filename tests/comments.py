# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS
"""What a comment, a document and a note in the vectors may not carry: a short
reference code, a commit or the number of a piece of work, the name of a machine
somebody runs this on, and a choice together with who made it or when.

The reader of comments and the forms of the codes are those of the hooks
(werkzeug/haken/rules.py). Three more kinds of text are read here: a list with
its reasons, the notes of a JSON file, which are its keys that begin with an
underscore, and a page of prose without its code.

The names of persons are not listed here, since a list would publish them. The
holder of the copyright stands in the head of each file, so that name is taken
from there and refused anywhere else.
"""
import json
import re

ROLE = (r"(?:owner|operator|maintainer|author|reviewer|lead|team|coordinator|agent|helper"
        r"|betreiber|autor|prüfer|leiter|helfer)s?\b")
CHOSE = r"(?:decided|approved|ruled|ordered|requested|signed\s+off|entschieden|freigegeben|genehmigt|angeordnet)"
DATE = r"(?:\d{1,2}\.\d{1,2}\.(?:\d{4})?|\d{4}-\d{2}-\d{2})"

#: Words that count pieces of work and not parts of the program.
NUMBERED = re.compile(r"\b(?:slice|scheibe|finding|befund|work order|auftrag)\s+#?\d+\b|\bhouse rule\b|\bhausregel\b", re.I)
#: A page may number rules of its own and name them; a comment has none.
RULE = re.compile(r"(?<!\ba )\b(?:rule|regel)\s+\d+\b", re.I)
#: A ruler above a group of cases, with the numbers the cases have in a list.
RULER = re.compile(r"-{20,}\s*(?:\d+(?:, \d+)*:|.*\(\d+(?:(?:, | to )\d+)*\)\s*$)")
#: A host behind a word that makes it one machine; "a VPS" of a reader is none.
#: The names of single hosts are not listed here, since a list would publish them.
MACHINE = re.compile(r"\b(?i:the|our|this|der|dem|den|unser|unserem) VPS\b")
CHOICE = re.compile("|".join((
    rf"\b{CHOSE}\s+(?:by|with|von|durch|mit)\s+(?:the\s+|our\s+|an?\s+|de[rmn]\s+)?{ROLE}",
    rf"\b{CHOSE}\s+by\s+us\b",
    rf"\b{ROLE}\s+(?:has\s+|have\s+|had\s+|hat\s+)?{CHOSE}\b",
    rf"\b(?:as|we)\s+(?:have\s+)?{CHOSE}\b",
    rf"\b(?:{CHOSE}|approval|ruling)\b.{{0,80}}{DATE}",
    rf"\b(?:decision|ruling|approval|entscheid)\s+(?:of|by|from|von|des|der)\s+(?:the\s+|our\s+|de[rs]\s+)?{ROLE}",
    rf"\b{ROLE}(?:['’]s?)?\s+(?:decision|ruling|approval|entscheid)\b",
)), re.I)
HOLDER = re.compile(r"Copyright \(C\) \d{4} (.+)")


def holder_of(text):
    """The words of the name the head of a file gives its copyright to."""
    return {word for line in text.split("\n")[:10] if (found := HOLDER.search(line)) for word in found.group(1).split()}


def listed(text):
    """Line number to comment of a list with its reasons behind each entry."""
    return {number: line if line.startswith("#") else line.partition(" # ")[2]
            for number, line in enumerate(text.split("\n"), 1) if line.startswith("#") or " # " in line}


def notes(text):
    """Line number to note of a JSON file: all that stands under a key that
    begins with an underscore, also when it goes on over more lines."""
    found, inside = {}, None
    for number, line in enumerate(text.split("\n"), 1):
        key = re.match(r'(\s*)"_[^"]*"\s*:.*?([\[{]?)\s*$', line)
        if inside is None and key and key.group(2):
            inside = key.group(1)
        if inside is not None or re.search(r'"_[^"]*"\s*:', line):
            found[number] = line
        if inside is not None and re.match(inside + r"[\]}]", line):
            inside = None
    return found


def prose(text):
    """Line number to line of a page, without its fenced code."""
    found, fenced = {}, False
    for number, line in enumerate(text.split("\n"), 1):
        if line.lstrip().startswith("```"):
            fenced = not fenced
        elif not fenced:
            found[number] = line
    return found


def remarks(rules, path, text):
    """Line number to what somebody reads in this file beside its code."""
    name = path.rsplit("/", 1)[-1]
    if name.endswith(".md"):
        return prose(text)
    if name.endswith(".json"):
        return notes(text)
    if name.endswith(".txt") or name == ".gitattributes":
        return listed(text)
    return rules.comments_of(path, text)


def faults(rules, path, text, holder=()):
    """[(line, what)] of one file. A sentence goes on over the end of a line, so
    each line is read with the one behind it and counts where a fault begins."""
    # What stands between backticks is quoted from the code.
    lines = {number: re.sub(r"`[^`]*`", "`", line) for number, line in remarks(rules, path, text).items()
             if not any(head.match(line) for head in rules.HEADER)}
    found = []
    for number, line in sorted(lines.items()):
        plain = rules.TECHNICAL.sub(" ", line)
        if rules.CHANNEL_CODE.search(plain) or rules.ORDER_CODE.search(plain):
            found.append((number, "a reference code"))
        if rules.HASH.search(line):
            found.append((number, "a commit"))
        both = f"{line} " + re.sub(r"^\s*(?://[/!]?|#+:?|\*)?\s*", "", lines.get(number + 1, ""))
        for what, pattern in (("a numbered piece of work", NUMBERED), ("a numbered piece of work", RULER),
                              *([] if path.endswith(".md") else [("a numbered piece of work", RULE)]),
                              ("a machine", MACHINE), ("a choice and who made it or when", CHOICE)):
            if any(match.start() < len(line) for match in pattern.finditer(line if pattern is RULER else both)):
                found.append((number, what))
        if any(re.search(rf"\b{re.escape(word)}\b", line) for word in holder):
            found.append((number, "the name of a person"))
    return found
