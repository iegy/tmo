# Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
# SPDX-License-Identifier: Apache-2.0

"""Read, verify, draw, convert and create TMO (.tmo) documents.

TMO is an open, Arabic-first replacement for PDF: fixed pages that look
the same everywhere, the real text in reading order, signatures and
password locks. This package is the same Rust code as the ``tmo``
command-line tool.

    import tmo

    doc = tmo.open("report.tmo")
    print(doc.title, doc.page_count, "pages")
    for s in doc.signatures:
        print(s["signer"], s["fingerprint"], s["status"]["kind"])
    print(doc.text)
    doc.save_pdf("report.pdf")

    data = tmo.build("# عنوان\\n\\nفقرة بالعربي و English.", paper="a5")
    open("new.tmo", "wb").write(data)
"""

from __future__ import annotations

import builtins
import json
import os
from importlib import resources
from typing import Any, Dict, List, Mapping, Optional, Tuple, Union

from . import _tmo
from ._tmo import TmoError

__version__: str = _tmo.__version__

__all__ = [
    "Document",
    "TmoError",
    "open",
    "build",
    "default_font",
    "is_encrypted",
    "encrypt",
    "generate_key",
    "fingerprint",
    "sign",
    "import_file",
    "__version__",
]

Source = Union[bytes, bytearray, memoryview, str, "os.PathLike[str]"]


def _read(source: Source) -> bytes:
    if isinstance(source, (bytes, bytearray, memoryview)):
        return bytes(source)
    with builtins.open(source, "rb") as f:
        return f.read()


class Document:
    """An opened document. Every chunk's checksum was checked, the
    document validated and its signatures verified when it was opened."""

    def __init__(self, native: "_tmo.Document", name: str = "document.tmo") -> None:
        self._doc = native
        self._name = name
        self._info: Optional[Dict[str, Any]] = None

    # -- what the file says about itself

    @property
    def info(self) -> Dict[str, Any]:
        """Metadata, integrity and structure: title, authors, lang, rtl,
        pages, fonts, chunks, encrypted, signatures and more."""
        if self._info is None:
            self._info = json.loads(self._doc.info_json())
        return self._info

    @property
    def title(self) -> Optional[str]:
        return self.info.get("title")

    @property
    def authors(self) -> List[str]:
        return list(self.info.get("authors") or [])

    @property
    def encrypted(self) -> bool:
        return bool(self.info["encrypted"])

    @property
    def signatures(self) -> List[Dict[str, Any]]:
        """Every signature the file has held. ``status["kind"]`` is
        ``valid``, ``modified`` (valid, but the file changed after it) or
        ``invalid``. Trust a signer by ``fingerprint``, not by name."""
        return list(self.info["signatures"])

    # -- content

    @property
    def text(self) -> str:
        """The whole document as plain text, in reading order."""
        return self._doc.plain_text()

    def content(self) -> Dict[str, Any]:
        """The structured content: headings, paragraphs, lists, tables..."""
        return json.loads(self._doc.content_json())

    def outline(self) -> List[Dict[str, Any]]:
        """Headings with their page and position."""
        return json.loads(self._doc.outline_json())

    def image(self, image_id: int) -> Optional[Tuple[bytes, Optional[str]]]:
        """The bytes and MIME type of a picture, by the id the content uses."""
        data = self._doc.image_data(image_id)
        return None if data is None else (data, self._doc.image_type(image_id))

    # -- pages

    @property
    def page_count(self) -> int:
        """Fixed pages; 0 for a document that only flows."""
        return self._doc.page_count()

    def page_size(self, index: int) -> Tuple[float, float]:
        """Width and height of a page in points."""
        return self._doc.page_size(index)

    def page_svg(self, index: int) -> str:
        """A page drawn as SVG, from the document's own fonts."""
        return self._doc.page_svg(index)

    def text_layer(self, index: int) -> List[Dict[str, Any]]:
        """The text lines of a page with their positions, in points."""
        return json.loads(self._doc.text_layer_json(index))

    # -- conversion

    def to_pdf(self, name: Optional[str] = None) -> bytes:
        """A tagged PDF with the same look and the real text, carrying the
        original .tmo file as an attachment."""
        return self._doc.to_pdf(name or self._name)

    def save_pdf(self, path: Union[str, "os.PathLike[str]"]) -> None:
        with builtins.open(path, "wb") as f:
            f.write(self.to_pdf())

    def __repr__(self) -> str:
        return f"<tmo.Document {self.title!r}, {self.page_count} pages>"


def open(source: Source, password: Optional[str] = None) -> Document:  # noqa: A001
    """Opens a .tmo file from a path or bytes. A locked file needs its
    password. Raises TmoError if the file is damaged or invalid."""
    name = "document.tmo"
    if not isinstance(source, (bytes, bytearray, memoryview)):
        name = os.path.basename(os.fspath(source))
    return Document(_tmo.Document(_read(source), password), name)


def default_font() -> bytes:
    """The Noto Naskh Arabic font that comes with the package (OFL 1.1)."""
    return resources.files(__name__).joinpath("fonts/NotoNaskhArabic-Regular.ttf").read_bytes()


def build(
    markdown: str,
    *,
    paper: str = "a4",
    dir: str = "auto",  # noqa: A002
    title: str = "",
    author: str = "",
    font: Optional[bytes] = None,
    images: Optional[Mapping[str, bytes]] = None,
) -> bytes:
    """Typesets Markdown into a .tmo file with fixed pages.

    ``paper`` is a3, a4, a5, b5, letter or legal, with ``-landscape`` for
    landscape. ``dir`` is auto, rtl or ltr. ``font`` is tried before the
    built-in font. ``images`` maps the names the Markdown uses in
    ``![alt](name)`` to PNG, JPEG or WebP bytes. An empty ``title`` means
    the first heading.
    """
    builder = _tmo.Builder(default_font(), font)
    for name, data in (images or {}).items():
        if not builder.set_image(name, bytes(data), 0):
            raise TmoError(f"not a PNG, JPEG or WebP picture: {name}")
    return builder.build(markdown, paper, dir, title, author)


def is_encrypted(source: Source) -> bool:
    """Whether a .tmo file is locked with a password."""
    return _tmo.is_encrypted(_read(source))


def encrypt(source: Source, password: str) -> bytes:
    """Locks a .tmo file with a password (AES-256-GCM, key from Argon2id)."""
    return _tmo.encrypt(_read(source), password)


def generate_key() -> Tuple[str, str, str]:
    """A new Ed25519 signing key: ``(secret, public, fingerprint)``.

    Keep ``secret`` private (it is the text of a key file, as ``tmo
    keygen`` writes); share ``public`` and ``fingerprint``."""
    return _tmo.generate_key()


def fingerprint(public_key: str) -> str:
    """The fingerprint of a public key given in base64."""
    return _tmo.fingerprint(public_key)


def sign(
    source: Source,
    secret_key: str,
    signer: Optional[str] = None,
    time: Optional[str] = None,
) -> bytes:
    """Signs the latest revision. The signature is added as a new
    revision, so the signed bytes never change. ``secret_key`` is the text
    of a key file; ``time`` defaults to now (the signer's own claim)."""
    return _tmo.sign(_read(source), secret_key, signer, time)


def import_file(source: Source, kind: Optional[str] = None, password: Optional[str] = None) -> Dict[str, Any]:
    """Reads a Word (.docx), PDF, HTML or .tmo file as Markdown with its
    pictures (base64), ready for :func:`build`. ``kind`` is docx, pdf,
    html or tmo; by default it comes from the file name."""
    if kind is None:
        if isinstance(source, (bytes, bytearray, memoryview)):
            raise TmoError("give kind= for bytes")
        kind = os.path.splitext(os.fspath(source))[1].lstrip(".").lower()
    data = _read(source)
    if kind in ("docx", "word"):
        out = _tmo.import_word(data)
    elif kind == "pdf":
        out = _tmo.import_pdf(data)
    elif kind in ("html", "htm"):
        out = _tmo.import_html(data)
    elif kind == "tmo":
        out = _tmo.import_tmo(data, password)
    else:
        raise TmoError(f"cannot import .{kind} files")
    return json.loads(out)
