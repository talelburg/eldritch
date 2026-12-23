"""The document-independent half of the Fantasy Flight document converters.

Fantasy Flight's PDFs are typeset the same way whatever they say: columns,
paragraphs split into poppler blocks, headings set at quantised line heights,
icons in a private-use font, and list ornaments read through WinAnsi. This
module turns poppler's ``pdftotext -bbox-layout`` geometry into rendered
paragraphs and checks a conversion against that geometry. Everything that
differs between documents -- where the furniture sits, what the footer says,
which line heights are headings, which codepoint is which icon -- arrives as a
``Layout`` the converter supplies.

The geometry says nothing about bold or italics. A converter that wants them
also commits ``pdftohtml -xml`` output and joins it on with ``join_fonts``; one
that doesn't leaves every ``Word.styles`` unset, and nothing else changes.

Standard library only, like the converters that import it. Only
``extract_geometry`` and ``extract_fonts`` need poppler installed.
"""

from __future__ import annotations

import collections
import enum
import hashlib
import re
import subprocess
import unicodedata
import xml.etree.ElementTree as ET
from collections.abc import Hashable, Iterable, Mapping
from dataclasses import dataclass
from pathlib import Path

XHTML = "{http://www.w3.org/1999/xhtml}"

# The sentinel standing in for a glyph poppler dropped. ``line_text`` inserts
# it wherever a gap between two words is too wide to be a space; naming what
# was dropped there is the converter's business.
GLYPH = "\ue000"

# The bullet and sub-bullet ornaments arrive as these characters because the
# ornament font is read through WinAnsi. They are list markers, not letters.
BULLET = "Æ"
SUB_BULLET = "="


class ConversionError(RuntimeError):
    """Raised when the document does not look the way the converter expects."""


@dataclass(frozen=True)
class Layout:
    """The measurements that differ from one document to the next.

    Every coordinate is in PostScript points, which is what poppler emits.
    Measure each value against the document rather than guessing it; the
    converter's SOURCE.md records how.
    """

    # Running furniture (page number, footer) sits at or below this y; no body
    # text does.
    furniture_y: float
    # The text lines allowed below ``furniture_y`` besides a page number. A
    # line there that is neither aborts the run, so furniture is checked
    # rather than assumed.
    footers: frozenset[str]
    # Minimum line heights for each heading level, highest level first:
    # ``(20.0, 17.5)`` makes a 20pt-or-taller paragraph level 1, a 17.5pt one
    # level 2, and anything shorter body text.
    headings: tuple[float, ...]
    # Private-use codepoint -> the token that replaces it, e.g. "[skull]".
    icons: Mapping[str, str]
    # A gutter is a vertical band at least this wide that no word occupies.
    gutter_width: float = 9.0
    # Two line fragments share a line when their top edges are this close.
    same_line_y: float = 2.0
    # A gap between two words at least this wide held a glyph poppler dropped.
    glyph_gap: float = 8.0


# --------------------------------------------------------------------------
# Page geometry
# --------------------------------------------------------------------------


class Style(enum.Flag):
    """How a character is set."""

    PLAIN = 0
    BOLD = enum.auto()
    ITALIC = enum.auto()


@dataclass
class Word:
    x0: float
    x1: float
    text: str
    # How each character of ``text`` is set, once ``join_fonts`` has read it.
    styles: list[Style] | None = None


@dataclass
class Line:
    y0: float
    y1: float
    # Which poppler block the line came from, compared for equality only. The
    # reader numbers blocks per page; a converter that cuts poppler's blocks
    # finer may key its pieces by something else, such as (block, column).
    block: Hashable
    words: list[Word]

    @property
    def x0(self) -> float:
        return self.words[0].x0

    @property
    def x1(self) -> float:
        return self.words[-1].x1

    @property
    def height(self) -> float:
        return self.y1 - self.y0

    @property
    def text(self) -> str:
        """The line's words, space-joined, with no glyph-gap marking."""
        return " ".join(word.text for word in self.words)


@dataclass
class Para:
    lines: list[Line]
    page: int

    @property
    def y0(self) -> float:
        return min(line.y0 for line in self.lines)

    @property
    def tallest_line(self) -> float:
        """A paragraph's type size, which is its tallest line's height."""
        return max(line.height for line in self.lines)


def extract_geometry(pdf: Path, xml_out: Path) -> str:
    """Regenerate committed page geometry from a PDF; return the PDF's sha256.

    Shells out to poppler's ``pdftotext``.
    """
    run_poppler(["pdftotext", "-bbox-layout"], pdf, xml_out)
    return hashlib.sha256(pdf.read_bytes()).hexdigest()


def extract_fonts(pdf: Path, xml_out: Path) -> None:
    """Regenerate the committed font runs, which ``read_font_runs`` reads.

    Shells out to poppler's ``pdftohtml``. Zoom 1 and unrounded coordinates put
    its output on the same scale as the geometry's.
    """
    options = ["-xml", "-i", "-q", "-zoom", "1", "-noroundcoord"]
    run_poppler(["pdftohtml", *options], pdf, xml_out)


def run_poppler(command: list[str], pdf: Path, xml_out: Path) -> None:
    """Run a poppler ``command`` that reads ``pdf`` and writes ``xml_out``."""
    tool = command[0]
    try:
        subprocess.run(
            [*command, str(pdf), str(xml_out)], check=True, capture_output=True
        )
    except FileNotFoundError:
        raise ConversionError(
            f"{tool} is not on PATH. It ships with poppler-utils, and is "
            f"needed only when regenerating {xml_out.name} from a PDF."
        ) from None
    except subprocess.CalledProcessError as error:
        raise ConversionError(f"{tool} failed: {error.stderr.decode()}") from None


def read_pages(xml_path: Path) -> list[list[Line]]:
    """Parse poppler's bbox XML into one list of lines per page."""
    root = ET.parse(xml_path).getroot()
    pages: list[list[Line]] = []
    for page in root.iter(XHTML + "page"):
        lines: list[Line] = []
        for index, block in enumerate(page.iter(XHTML + "block")):
            for line in block.iter(XHTML + "line"):
                words = [
                    Word(float(w.get("xMin")), float(w.get("xMax")), w.text)
                    for w in line
                    if w.tag == XHTML + "word" and w.text
                ]
                if not words:
                    continue
                lines.append(
                    Line(
                        y0=float(line.get("yMin")),
                        y1=float(line.get("yMax")),
                        block=index,
                        words=words,
                    )
                )
        pages.append(lines)
    return pages


# --------------------------------------------------------------------------
# Fonts
# --------------------------------------------------------------------------


@dataclass
class FontRun:
    """A run of text on one line, and how each of its characters is set."""

    x0: float
    y0: float
    height: float
    # The run's characters, without its whitespace.
    chars: list[tuple[str, Style]]

    @property
    def middle(self) -> float:
        return self.y0 + self.height / 2


def read_font_runs(xml_path: Path) -> list[list[FontRun]]:
    """Parse ``extract_fonts``' XML into one list of runs per page."""

    def styled(element: ET.Element, style: Style) -> list[tuple[str, Style]]:
        style |= {"b": Style.BOLD, "i": Style.ITALIC}.get(element.tag, Style.PLAIN)
        chars = [(char, style) for char in element.text or ""]
        for child in element:
            # A child's tail is outside it, so it is set as this element is.
            chars += styled(child, style)
            chars += [(char, style) for char in child.tail or ""]
        return chars

    pages = []
    for page in ET.parse(xml_path).getroot().iter("page"):
        runs = []
        for text in page.iter("text"):
            chars = [
                (char, style)
                for char, style in styled(text, Style.PLAIN)
                if not char.isspace()
            ]
            if chars:
                runs.append(
                    FontRun(
                        x0=float(text.get("left")),
                        y0=float(text.get("top")),
                        height=float(text.get("height")),
                        chars=chars,
                    )
                )
        pages.append(runs)
    return pages


def join_fonts(lines: list[Line], runs: list[FontRun], page: int) -> None:
    """Set the styles of every word in ``lines`` from the page's font runs.

    A run belongs to the line whose middle is nearest its own, among those it
    starts within. The two files must then spell each line alike, character by
    character, but for two differences: the geometry doubles a list marker, and
    keeps a non-breaking hyphen that the runs give as a plain one. A line that
    differs in any other way aborts, as does a run on no line, so emphasis is
    never lost or misplaced silently.
    """
    by_line: list[list[FontRun]] = [[] for _ in lines]
    for run in runs:
        within = [
            (abs((line.y0 + line.y1) / 2 - run.middle), index)
            for index, line in enumerate(lines)
            if line.x0 - 1 <= run.x0 <= line.x1 and line.y0 <= run.middle <= line.y1
        ]
        if not within:
            text = "".join(char for char, _ in run.chars)
            raise ConversionError(
                f"page {page}: the font run {text[:70]!r} is on no line of the geometry"
            )
        by_line[min(within)[1]].append(run)

    for line, on_line in zip(lines, by_line):
        chars = [
            char
            for run in sorted(on_line, key=lambda run: run.x0)
            for char in run.chars
        ]
        # The doubled marker is two words of the geometry and one character here.
        texts = [word.text for word in line.words]
        if texts[:2] in ([BULLET] * 2, [SUB_BULLET] * 2):
            chars = chars[:1] + chars
        spelled = "".join(char for char, _ in chars)
        if spelled != "".join(texts).replace("\u2011", "-"):
            raise ConversionError(
                f"page {page}: the geometry reads {line.text[:70]!r} where the "
                f"font runs read {spelled[:70]!r}"
            )
        at = 0
        for word in line.words:
            end = at + len(word.text)
            word.styles = [style for _, style in chars[at:end]]
            at = end


def drop_furniture(lines: list[Line], page: int, layout: Layout) -> list[Line]:
    """Remove the page number and the running footer, and only those.

    The furniture threshold may have little clearance over the lowest body
    line, which is not much to trust silently, so what it drops is checked
    rather than assumed: anything below the line must be a footer or a page
    number.
    """
    kept, dropped = [], []
    for line in lines:
        (dropped if line.y0 >= layout.furniture_y else kept).append(line)
    for line in dropped:
        text = line.text
        if text not in layout.footers and not re.fullmatch(r"\d{1,2}", text):
            raise ConversionError(
                f"page {page}: {text!r} sits below the body text but is "
                "neither a running footer nor a page number"
            )
    return kept


def column_edges(lines: list[Line], layout: Layout) -> list[float]:
    """Find each column's left edge by locating the vertical gutters.

    Works from where ink actually falls rather than from an assumed grid: a
    gutter is a band of x that no word on the page occupies. That handles any
    number of columns, including a single-column page, without any of them
    being special-cased.
    """
    if not lines:
        return []
    left = min(line.x0 for line in lines)
    right = max(line.x1 for line in lines)
    occupied = [False] * (int(right - left) + 2)
    for line in lines:
        for word in line.words:
            for bin_ in range(int(word.x0 - left), int(word.x1 - left) + 1):
                occupied[bin_] = True

    edges = [left]
    run = 0
    for offset, ink in enumerate(occupied):
        if ink:
            if run >= layout.gutter_width:
                edges.append(left + offset)
            run = 0
        else:
            run += 1
    return edges


def columns(lines: list[Line], layout: Layout) -> list[list[Line]]:
    """Split a page's lines into columns, each ordered top to bottom."""
    edges = column_edges(lines, layout)
    buckets: list[list[Line]] = [[] for _ in edges]
    for line in lines:
        index = max(i for i, edge in enumerate(edges) if edge <= line.x0 + 0.5)
        buckets[index].append(line)
    for index, bucket in enumerate(buckets):
        bucket.sort(key=lambda line: (line.y0, line.x0))
        if index + 1 < len(edges):
            for line in bucket:
                if line.x1 > edges[index + 1]:
                    raise ConversionError(
                        f"a line runs from column {index} across the gutter at "
                        f"x={edges[index + 1]:.0f}: "
                        f"{line.text[:70]!r}. "
                        "The columns were not split where the page splits them."
                    )
    return [bucket for bucket in buckets if bucket]


def paragraphs(column: list[Line], page: int, layout: Layout) -> list[Para]:
    """Group a column's lines into paragraphs.

    Poppler's blocks are paragraphs, with one wrinkle: a line containing an
    icon it could not map is split into two blocks at the gap. Blocks whose
    vertical extents overlap are therefore the same paragraph, reassembled.
    """
    groups: list[list[Line]] = []
    for line in column:
        placed = False
        for group in groups:
            same_block = any(other.block == line.block for other in group)
            same_line = any(
                abs(line.y0 - other.y0) < layout.same_line_y for other in group
            )
            if same_block or same_line:
                group.append(line)
                placed = True
                break
        if not placed:
            groups.append([line])

    merged: list[Para] = []
    for group in groups:
        merged.append(Para(lines=merge_lines(group, layout), page=page))
    merged.sort(key=lambda para: para.y0)
    return merged


def merge_lines(lines: list[Line], layout: Layout) -> list[Line]:
    """Rejoin line fragments that a dropped icon split across two blocks.

    Fragments are merged on a shared top edge rather than on overlapping
    extents: leading is tighter than the line box in places, so consecutive
    lines can overlap vertically by more than a point.
    """
    out: list[Line] = []
    for line in sorted(lines, key=lambda line: (line.y0, line.x0)):
        if out and abs(line.y0 - out[-1].y0) < layout.same_line_y:
            previous = out[-1]
            previous.words = sorted(previous.words + line.words, key=lambda w: w.x0)
            previous.y1 = max(previous.y1, line.y1)
        else:
            out.append(
                Line(y0=line.y0, y1=line.y1, block=line.block, words=list(line.words))
            )
    return out


def heading_level(para: Para, layout: Layout) -> int:
    """A paragraph's heading level from its line height: 1, 2, ... or 0 for body."""
    for level, height in enumerate(layout.headings, start=1):
        if para.tallest_line >= height:
            return level
    return 0


# --------------------------------------------------------------------------
# Text
# --------------------------------------------------------------------------


def normalise(text: str) -> str:
    """Fold the typographic variation that stops two spellings matching."""
    text = unicodedata.normalize("NFKC", text)
    text = text.replace("\u2019", "'").replace("\u2018", "'")
    text = text.replace("\u201c", '"').replace("\u201d", '"')
    text = text.replace("\u2013", "-").replace("\u2014", "-").replace("\u2011", "-")
    return re.sub(r"\s+", " ", text).strip()


def slug(title: str) -> str:
    """A heading as a filename stem: alphanumerics and underscores."""
    cleaned = re.sub(r"[^A-Za-z0-9 ]", "", normalise(title))
    return "_".join(cleaned.split())


def line_text(line: Line, layout: Layout) -> str:
    """Render one line, marking every gap a dropped glyph left with ``GLYPH``."""
    parts = [line.words[0].text]
    for previous, word in zip(line.words, line.words[1:]):
        if word.x0 - previous.x1 >= layout.glyph_gap:
            parts.append(GLYPH)
        parts.append(word.text)
    return " ".join(parts)


def para_text(para: Para, vocabulary: set[str], layout: Layout) -> str:
    """Render a paragraph, rejoining words the page broke across two lines."""
    text = ""
    for line in para.lines:
        rendered = line_text(line, layout)
        if text.endswith("-") and rendered[:1].islower():
            if not keeps_hyphen(text, rendered, vocabulary):
                text = text[:-1]
            text += rendered
        else:
            text = f"{text} {rendered}" if text else rendered
    return text


def keeps_hyphen(before: str, after: str, vocabulary: set[str]) -> bool:
    """Decide whether a hyphen at a line break belongs to the word.

    Documents break lines at real hyphens -- "Witch-Haunted", "out-of-play"
    -- but also hyphenate a word that is not hyphenated anywhere else. The
    document's own usage settles which: if the unhyphenated spelling appears
    elsewhere in it and the hyphenated one never does, the hyphen was the
    typesetter's.
    """
    stem = before.split()[-1][:-1]
    tail = after.split()[0]
    plain = inflections(stem + tail)
    hyphenated = inflections(stem + "-" + tail)
    return not (plain & vocabulary and not hyphenated & vocabulary)


def inflections(word: str) -> set[str]:
    """A word and the endings the document might have written it with.

    A document can break "repurchased" across a line and spell the word
    unhyphenated elsewhere -- but as "repurchase". Matching only the exact
    form would miss the evidence that is plainly there.
    """
    stem = normalise(word).lower().strip(".,;:!?\"')")
    forms = {stem}
    for ending in ("d", "s", "es", "ed", "ing"):
        forms.add(stem + ending)
        if stem.endswith(ending):
            forms.add(stem[: -len(ending)])
    return forms


def document_vocabulary(pages: list[list[Line]]) -> set[str]:
    """Every word the document spells out on a line of its own accord."""
    words = set()
    for lines in pages:
        for line in lines:
            for word in line.words:
                words.add(normalise(word.text).lower().strip(".,;:!?\"')"))
    return words


def is_private_use(char: str) -> bool:
    return 0xE000 <= ord(char) <= 0xF8FF or 0xF0000 <= ord(char) <= 0x10FFFF


def replace_icons(text: str, layout: Layout, where: str) -> str:
    """Turn private-use codepoints into the layout's icon tokens.

    ``GLYPH`` is left in place for the converter to resolve. Any other
    codepoint the layout does not map aborts the run: an unnamed glyph must
    never reach the markdown.
    """
    for char in text:
        if is_private_use(char) and char != GLYPH and char not in layout.icons:
            raise ConversionError(
                f"{where}: unmapped private-use codepoint U+{ord(char):04X}. "
                "The icon font has changed; extend the converter's icon map "
                "rather than dropping the glyph."
            )
    for char, token in layout.icons.items():
        text = text.replace(char, token)
    return text


def render_body(text: str) -> list[str]:
    """Turn one paragraph of body text into markdown blocks.

    Usually one block out for one in. But where a whole list sits in a single
    block, its markers arrive inline, mid-paragraph, and the list has to be cut
    back apart at them. The two ornaments are safe to split on: neither is
    ever a letter in these documents.
    """
    text = re.sub(r"\s+", " ", text).strip()
    blocks = []
    for item in re.split(rf"\s*(?=[{BULLET}{SUB_BULLET}] )", text):
        if item.startswith(BULLET + " "):
            blocks.append("- " + item[len(BULLET) + 1 :])
        elif item.startswith(SUB_BULLET + " "):
            blocks.append("  - " + item[len(SUB_BULLET) + 1 :])
        elif item:
            blocks.append(item)
    return blocks


def continues(previous: str, text: str) -> bool:
    """Whether ``text`` carries on the block ``previous`` rather than starting one.

    A bullet whose text hangs to the right of its marker is emitted as two
    blocks -- the first line, then the rest -- so a paragraph that opens
    lower-case after one that ends mid-sentence is the same thought.
    """
    if previous.startswith("#") or not text[:1].islower():
        return False
    return previous.rstrip()[-1:] not in '.!?:"\u201d\u2026'


# --------------------------------------------------------------------------
# Completeness
# --------------------------------------------------------------------------


def letters(text: str) -> list[str]:
    """Text reduced to the characters that carry its content.

    Everything a conversion is allowed to change is discarded: whitespace, the
    icon tokens it inserts, the hyphens it decides about at a line break, the
    list markers it rewrites. What is left is what must survive intact.
    """
    text = re.sub(r"\[[a-z_0-9]+\]", "", text).replace(BULLET, "")
    return sorted(char for char in normalise(text).lower() if char.isalnum())


def check_completeness(
    converted: Iterable[str], pages: list[list[Line]], layout: Layout
) -> str | None:
    """Check that a conversion says everything the page geometry says.

    Byte-comparing a re-conversion proves the converter is deterministic, and
    ordering invariants prove the columns were read in the right order.
    Neither would notice text quietly going missing -- a line dropped as
    furniture, a paragraph lost to a bad column split. This counts every
    character on both sides.

    ``converted`` is the content the converter produced from ``pages``, with
    anything it added of its own (a generated index, transcriber's notes)
    already left out. Returns a description of the mismatch, or None.
    """
    source = "".join(
        word.text
        for number, lines in enumerate(pages, start=1)
        for line in drop_furniture(lines, number, layout)
        for word in line.words
    )
    expected, actual = letters(source), letters("".join(converted))
    if expected == actual:
        return None

    missing = collections.Counter(expected) - collections.Counter(actual)
    extra = collections.Counter(actual) - collections.Counter(expected)
    return (
        f"the conversion has {len(actual)} content characters where the page "
        f"geometry has {len(expected)}"
        + (f"; missing {dict(missing.most_common(5))}" if missing else "")
        + (f"; extra {dict(extra.most_common(5))}" if extra else "")
    )
