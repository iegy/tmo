# Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
# SPDX-License-Identifier: Apache-2.0
"""Every piece of Arabic interface text in the apps' pages has its English.

Text needs data-en on its element or an element around it; an attribute
(title, aria-label, placeholder, alt, content) needs data-en-<name> beside
it. Elements marked data-i18n="skip" hold sample text, not interface.
Run: python3 viewer/check-i18n.py
"""

import re
import sys
from html.parser import HTMLParser
from pathlib import Path

ARABIC = re.compile(r"[؀-ۿ]")
ATTRS = ("title", "aria-label", "placeholder", "alt", "content", "label")
VOID = {"area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"}
PAGES = ("view.html", "create.html")


class Check(HTMLParser):
    def __init__(self, name):
        super().__init__()
        self.name = name
        self.stack = []  # True where text is covered
        self.missing = []

    def covered(self):
        return any(self.stack)

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        for k in ATTRS:
            if tag == "meta" and a.get("name") == "author":
                continue  # the author's name in both scripts
            if a.get(k) and ARABIC.search(a[k]) and f"data-en-{k}" not in a:
                self.missing.append(f"{self.name}:{self.getpos()[0]}: <{tag}> {k}={a[k]!r}")
        if tag not in VOID:
            self.stack.append("data-en" in a or a.get("data-i18n") == "skip")

    def handle_endtag(self, tag):
        if tag not in VOID and self.stack:
            self.stack.pop()

    def handle_data(self, data):
        if ARABIC.search(data) and not self.covered():
            self.missing.append(f"{self.name}:{self.getpos()[0]}: {data.strip()[:60]!r}")


def main():
    here = Path(__file__).parent
    missing = []
    for page in PAGES:
        c = Check(page)
        c.feed((here / page).read_text(encoding="utf-8"))
        missing += c.missing
    for m in missing:
        print(m)
    if missing:
        print(f"{len(missing)} pieces of Arabic text have no English.")
        sys.exit(1)
    print("Every piece of interface text has its English.")


if __name__ == "__main__":
    main()
