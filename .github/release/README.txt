TMO command-line tool (tmo)
Copyright (c) 2026 Mohammed Hussein (https://iegy.net). Apache-2.0, see LICENSE and NOTICE.
https://github.com/iegy/tmo

tmo is a command-line tool: it has no window of its own. On Windows,
double-clicking tmo.exe shows how to use it. Without a terminal:

    Drop a Word, PDF, HTML or Markdown file on tmo.exe, or into the
    window that a double-click opens and press Enter: a .tmo file
    appears next to the original.
    Drop a .tmo file the same way: it checks the file and its signatures.

To read, print and write documents with a window, use the viewer
(https://iegy.net/tmo/view.html) and install it as an app from there:
it opens .tmo files with a double-click and works offline.

In a terminal (on Windows, type cmd in the folder's address bar), put
`tmo` (or `tmo.exe`) somewhere on your PATH, or run it from this folder.

Make a .tmo file from Markdown, Word, PDF or HTML (an Arabic/Latin font is
built in):
    tmo build document.md -o document.tmo
    tmo build report.docx -o report.tmo
    tmo build report.pdf -o report.tmo
    tmo build page.html -o page.tmo

View it in the browser:      https://iegy.net/tmo/
Write one in the browser:    https://iegy.net/tmo/create.html

More:
    tmo convert document.tmo -o document.pdf    tagged PDF, same look, real text
    tmo keygen -o me.key                         signing key (keep me.key private)
    tmo sign document.tmo --key me.key --name "Your Name"
    tmo verify document.tmo
    tmo encrypt document.tmo -o locked.tmo       asks for a password
    tmo decrypt locked.tmo -o open.tmo
    tmo --help

macOS: the first time, macOS may refuse to open a downloaded tool. Run
    xattr -d com.apple.quarantine tmo
in this folder, or allow it in System Settings > Privacy & Security.

The built-in font is Noto Naskh Arabic, SIL Open Font License 1.1
(see OFL-NotoNaskhArabic.txt).
