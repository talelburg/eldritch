#!/usr/bin/env python3
"""Vendor Fantasy Flight's campaign guides into the repo as verbatim markdown.

Two subcommands:

    convert [--pdf PATH]   convert the committed raw files into markdown
    verify                 re-convert and byte-compare against what is on disk

Standard library only, by design. ``convert`` reads the committed geometry and
font runs under ``data/campaign-guides/raw/`` and needs nothing else installed;
``--pdf`` regenerates both from a PDF and is the only path that shells out to
poppler.

The procedure and the reasoning live in ``data/campaign-guides/SOURCE.md``;
read that before running anything in this file. The document-independent half
-- page geometry, fonts, columns, paragraphs, headings, list markers and the
completeness check -- lives in ``ffg_geometry.py`` beside this file. What is
here is each guide's own: its measurements, its icons, its file split, its
transcriber's notes and the ordering its structure checks expect. A second
guide is a second ``Guide`` value in ``GUIDES``, not a second converter.
"""

from __future__ import annotations

import argparse
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path

# ``python3 -I`` keeps the script's own directory off ``sys.path``, so the
# shared module is found explicitly rather than by luck of the invocation.
sys.path.insert(0, str(Path(__file__).resolve().parent))

from ffg_geometry import (  # noqa: E402
    BULLET,
    GLYPH,
    SUB_BULLET,
    ConversionError,
    Layout,
    Line,
    Para,
    Style,
    Word,
    check_completeness,
    column_edges,
    columns,
    continues,
    document_vocabulary,
    drop_furniture,
    extract_fonts,
    extract_geometry,
    heading_level,
    is_private_use,
    join_fonts,
    normalise,
    para_text,
    paragraphs,
    read_font_runs,
    read_pages,
    render_body,
    replace_icons,
)

REPO_ROOT = Path(__file__).resolve().parent.parent
GUIDES_DIR = REPO_ROOT / "data" / "campaign-guides"
RAW_DIR = GUIDES_DIR / "raw"

# The files a conversion does not write: the hand-transcribed campaign log.
HAND_WRITTEN = "campaign_log.md"
INDEX = "README.md"

# A transcriber's note, as rendered. The completeness check strips every line
# of this shape before counting, because a note is not the publisher's text.
NOTE = "> *[Transcriber: {}]*"
NOTE_LINE = re.compile(r"^> \*\[Transcriber: .*\]\*$", re.MULTILINE)


# --------------------------------------------------------------------------
# Guides
# --------------------------------------------------------------------------

# The chaos-token icons, U+F217B-U+F2180. They come in the same order as the
# Official FAQ's U+F25B-U+F260. Five were confirmed against the Standard bag
# on p. 1, and U+F217E, which appears once, by rendering p. 6 at 300 dpi --
# see SOURCE.md, "Identifying the icons". An unmapped codepoint aborts the run.
CORE_ICONS = {
    "\U000f217b": "[skull]",
    "\U000f217c": "[cultist]",
    "\U000f217d": "[auto_fail]",
    "\U000f217e": "[elder_thing]",
    "\U000f217f": "[elder_sign]",
    "\U000f2180": "[tablet]",
}


@dataclass(frozen=True)
class Guide:
    """Everything about one campaign guide that the shared core does not know."""

    # Directory under data/campaign-guides/ the markdown is written to.
    directory: str
    # The guide's title, for the generated index.
    title: str
    # The committed geometry, under data/campaign-guides/raw/.
    raw: str
    # The committed font runs, beside it.
    raw_fonts: str
    # Measurements for the prose pages.
    layout: Layout
    # The campaign log sheet, which has its own furniture and its own
    # completeness comparison against the hand-written campaign_log.md.
    log_page: int
    log_layout: Layout
    # The file everything before the first boundary goes to.
    first_file: str
    # Heading text -> the file it opens. A heading not listed here stays in
    # the file it falls in, as "The End…or Is It?" does.
    boundaries: tuple[tuple[str, str], ...]
    # Scenario file -> how many numbered resolutions and intros it has. The
    # structure checks hold the conversion to these.
    resolutions: tuple[tuple[str, int], ...]
    intros: tuple[tuple[str, int], ...]
    # Campaign Setup's numbered steps, in the first file.
    setup_steps: int
    # Run-in subheadings set in bold at body size, which line height cannot
    # find. Each must match a paragraph exactly, or the run aborts.
    subheadings: tuple[str, ...]
    # Pages that carry card thumbnails, and the line height under which text
    # is a thumbnail's rather than the guide's. The thumbnails' words are
    # card text, set at 2-5pt in a grid poppler reads row by row across the
    # cards; they are described by a transcriber's note instead.
    thumbnail_pages: frozenset[int]
    thumbnail_height: float
    # How far right of a list marker a paragraph must start to continue that
    # list item rather than begin a new paragraph.
    continuation_indent: float
    # (anchor, note): the note is placed after the one block containing the
    # anchor. An anchor that matches no block, or more than one, aborts.
    notes: tuple[tuple[str, str], ...] = field(default=())

    @property
    def out_dir(self) -> Path:
        return GUIDES_DIR / self.directory

    @property
    def raw_path(self) -> Path:
        return RAW_DIR / self.raw

    @property
    def raw_fonts_path(self) -> Path:
        return RAW_DIR / self.raw_fonts


# Poppler emits every coordinate in PostScript points, and every threshold
# below was measured against the guide rather than guessed -- see SOURCE.md,
# "How the conversion works".
NIGHT_OF_THE_ZEALOT = Guide(
    directory="night-of-the-zealot",
    title="Night of the Zealot",
    raw="night_of_the_zealot_campaign_guide.bbox.xml",
    raw_fonts="night_of_the_zealot_campaign_guide.fonts.xml",
    layout=Layout(
        # The page number sits at y=516.1 on pp. 2-7; the lowest body line,
        # p. 1's "Players are now ready to set up Part I", at y=499.8.
        furniture_y=510.0,
        footers=frozenset(),
        # Line heights: body 11.2-11.5pt, a bullet line 13.7pt (its ornament
        # is taller than the text), a sub-bullet 12.5pt and "until the end of
        # the scenario" 13.9pt. Headings: "Setup" and "The Campaign Log"
        # 16.3pt, "Suggested Location Placement" 18.3pt, "DO NOT READ" and
        # "Campaign Setup" 18.6pt; a Part title 20.9pt, the cover title 23.2pt.
        headings=(20.0, 15.0),
        icons=CORE_ICONS,
        # The gutter on pp. 1, 4 and 6 is 9.0pt -- from 265.5 to 274.5 -- and
        # the FAQ's 9.0 threshold misses it by binning. Nothing within a
        # column comes close to 6pt of clear space all the way down a page.
        gutter_width=6.0,
    ),
    log_page=8,
    log_layout=Layout(
        # The photocopy line sits at y=504.3; the sheet's lowest field,
        # "Cultists Who Got Away", at y=424.8.
        furniture_y=500.0,
        footers=frozenset(
            {
                "Permission granted to photocopy for personal use only. © 2016 FFG.",
                "Campaign Log also available for download at www.fantasyflightgames.com",
            }
        ),
        headings=(),
        icons=CORE_ICONS,
    ),
    first_file="campaign_setup.md",
    boundaries=(
        ("Part I: The Gathering", "the_gathering.md"),
        ("Expanded Campaign Rules", "expanded_campaign_rules.md"),
        ("Part II: The Midnight Masks", "the_midnight_masks.md"),
        ("Part III: The Devourer Below", "the_devourer_below.md"),
    ),
    resolutions=(
        ("the_gathering.md", 3),
        ("the_midnight_masks.md", 2),
        ("the_devourer_below.md", 3),
    ),
    intros=(
        ("the_gathering.md", 0),
        ("the_midnight_masks.md", 3),
        ("the_devourer_below.md", 0),
    ),
    setup_steps=4,
    subheadings=(
        "Earning and Spending Experience",
        "Trauma, Death, and Insanity",
    ),
    thumbnail_pages=frozenset({5}),
    # Thumbnail text is 1.8-4.4pt; the smallest of the guide's own is 11.2pt.
    thumbnail_height=6.0,
    # A bullet's text hangs 13.5pt right of its marker and a sub-bullet's
    # 9.0pt; a resolution in a DO NOT READ box starts level with the bullets
    # before it.
    continuation_indent=4.0,
    notes=(
        (
            "Gathering, Rats, Ghouls, Striking Fear, Ancient Evils, and Chilling "
            "Cold. These sets are indicated by the following icons:",
            "below this bullet the page prints a row of six encounter-set "
            "icons, one for each set the bullet names: The Gathering, Rats, "
            "Ghouls, Striking Fear, Ancient Evils, and Chilling Cold. The icons "
            "have no text layer.",
        ),
        (
            "Midnight Masks, Chilling Cold, Nightgaunts, Dark Cult, and Locked "
            "Doors. These sets are indicated by the following icons:",
            "below this bullet the page prints a row of five encounter-set "
            "icons, one for each set the bullet names: The Midnight Masks, "
            "Chilling Cold, Nightgaunts, Dark Cult, and Locked Doors. The icons "
            "have no text layer.",
        ),
        (
            "This set is indicated by the following icon:",
            "beside this bullet the page prints the Cult of Umôrdhoth "
            "encounter-set icon. It has no text layer.",
        ),
        (
            "Suggested Location Placement for",
            "the page prints a grid of nine location cards, three rows of "
            "three, with no lines drawn between them. Top row, left to right: "
            "Northside, Downtown, Easttown. Middle row: Miskatonic University, "
            "Rivertown, Graveyard. Bottom row: St. Mary’s Hospital, Southside, "
            "Your House. The cards are printed whole, their text set at "
            "1.8–4.4pt. Only their names, read off the title bars, are given "
            "here: card text is cited from the card data, not from the guide.",
        ),
        (
            "Devourer Below, Ancient Evils, Striking Fear, Ghouls, and Dark "
            "Cult. These sets are indicated by the following icons:",
            "below this bullet the page prints a row of five encounter-set "
            "icons, one for each set the bullet names: The Devourer Below, "
            "Ancient Evils, Striking Fear, Ghouls, and Dark Cult. The icons "
            "have no text layer.",
        ),
        (
            "Agents of Cthulhu, or Agents of Hastur. These sets are indicated "
            "by the following icons:",
            "between “the following icons:” and “Without looking” the page "
            "prints a row of four encounter-set icons, one for each set the "
            "bullet names: Agents of Yog-Sothoth, Agents of Shub-Niggurath, "
            "Agents of Cthulhu, and Agents of Hastur. The icons have no text "
            "layer.",
        ),
    ),
)

GUIDES = (NIGHT_OF_THE_ZEALOT,)


# --------------------------------------------------------------------------
# Page reading
# --------------------------------------------------------------------------


def body_pages(guide: Guide, pages: list[list[Line]]) -> list[list[Line]]:
    """The prose pages, with the card thumbnails' text taken out.

    The thumbnails are allowed only where the guide says they are: a line that
    small anywhere else aborts, so the filter is checked rather than assumed.
    """
    out = []
    for number, lines in enumerate(pages, start=1):
        if number == guide.log_page:
            continue
        kept = []
        for line in lines:
            if line.height >= guide.thumbnail_height:
                kept.append(line)
            elif number not in guide.thumbnail_pages:
                raise ConversionError(
                    f"page {number}: {line.text!r} is "
                    f"{line.height:.1f}pt tall, which only card thumbnails are, "
                    "and this page has none"
                )
        out.append(kept)
    return out


def set_styles(guide: Guide, prose: list[list[Line]]) -> None:
    """Join the font runs onto ``body_pages``' lines, thumbnails' left out."""
    pages = read_font_runs(guide.raw_fonts_path)
    del pages[guide.log_page - 1]
    if len(pages) != len(prose):
        raise ConversionError(
            f"{guide.raw_fonts} has {len(pages)} prose pages where {guide.raw} "
            f"has {len(prose)}"
        )
    for number, (lines, runs) in enumerate(zip(prose, pages), start=1):
        kept = [run for run in runs if run.height >= guide.thumbnail_height]
        join_fonts(lines, kept, number)


def split_page(lines: list[Line], page: int, layout: Layout) -> list[tuple[Para, bool]]:
    """A page's paragraphs in reading order, each flagged if it is the banner.

    The order is any banner first, then column by column.

    Poppler joins words across the gutter into one line on several pages --
    "The Ghouls Hunger… Campaign Setup" on p. 1 is one line to it -- so the
    gutters are found from body-height lines and every line is cut at them,
    word by word. A line with a word *straddling* a gutter is a banner, the
    centred cover title, and must sit above everything else on the page.
    """
    # The smallest heading height: anything shorter is body text.
    heading_floor = layout.headings[-1]
    body = [line for line in lines if line.height < heading_floor]
    gutters = column_edges(body, layout)[1:]

    def column_of(x0: float) -> int:
        return sum(1 for gutter in gutters if x0 >= gutter - 0.5)

    banners: list[Line] = []
    cut: list[Line] = []
    for line in lines:
        if any(w.x0 < g - 0.5 < w.x1 for w in line.words for g in gutters):
            banners.append(line)
            continue
        fragments: list[list[Word]] = []
        for word in line.words:
            if fragments and column_of(word.x0) == column_of(fragments[-1][-1].x0):
                fragments[-1].append(word)
            else:
                fragments.append([word])
        for words in fragments:
            # A fragment keeps its block within its own column only: poppler's
            # block spanned both, and is two paragraphs, not one.
            block = (line.block, column_of(words[0].x0))
            cut.append(Line(y0=line.y0, y1=line.y1, block=block, words=words))

    if banners and cut and max(b.y0 for b in banners) > min(c.y0 for c in cut):
        raise ConversionError(
            f"page {page}: a line crosses the gutter below the top of the page: "
            f"{banners[-1].text[:70]!r}"
        )

    out = []
    if banners:
        out.append((Para(lines=sorted(banners, key=lambda b: b.y0), page=page), True))
    for column in columns(cut, layout):
        out.extend((para, False) for para in paragraphs(column, page, layout))
    return out


# The space before a word that opens with closing punctuation. Poppler
# sometimes emits the punctuation as a word of its own, at an ordinary word
# gap: p. 4 prints "speak of,”" and poppler reads "speak of ,”". The set is
# narrow on purpose, holding only characters that never open a word. "."
# counts only when no digit follows, so a ".38" would keep its space; "’" is
# left out because it also opens elisions ("’em"), and "…" because it can
# open a trailing-off phrase. The rule is this guide's, not the shared core's:
# the Official FAQ's geometry has words opening with ")", "…”" and ".38", and
# its conversion is left as it was verified.
CLOSING_PUNCTUATION = re.compile(r" (?=[,;:!?\u201d)]|\.(?!\d))")


def paragraph_text(
    para: Para, banner: bool, vocabulary: set[str], layout: Layout
) -> str:
    """Render a paragraph, with its list ornaments and icons resolved.

    The bullet ornament reads as two characters, "Æ Æ", and the sub-bullet as
    "= ="; each pair is one marker.
    """
    where = f"page {para.page}"
    if banner:
        # The cover title is two lines in two type sizes, "Campaign Guide"
        # over the campaign's name: one heading, its lines kept apart.
        text = " — ".join(line.text for line in para.lines)
    else:
        text = para_text(para, vocabulary, layout)
    text = CLOSING_PUNCTUATION.sub("", text)
    text = text.replace(f"{BULLET} {BULLET} ", f"{BULLET} ")
    text = text.replace(f"{SUB_BULLET} {SUB_BULLET} ", f"{SUB_BULLET} ")
    if GLYPH in text:
        raise ConversionError(
            f"{where}: a gap wide enough to have held a dropped glyph, in "
            f"{normalise(text.replace(GLYPH, '␣'))[:70]!r}. This guide's icons "
            "all carry codepoints, so something new is on the page."
        )
    return replace_icons(text, layout, where)


# --------------------------------------------------------------------------
# Emphasis
# --------------------------------------------------------------------------

# How a paragraph's characters are set: one entry for each character on the
# page that isn't a space, in reading order.
Source = list[tuple[str, Style]]

# A character of rendered text, an icon's token being one.
RENDERED = re.compile(r"\[[a-z_]+\]|\S")

# Markers in the order they open when both open together.
MARKERS = ((Style.BOLD, "**"), (Style.ITALIC, "*"))


def para_source(para: Para) -> Source:
    return [
        char
        for line in para.lines
        for word in line.words
        for char in zip(word.text, word.styles, strict=True)
    ]


def take_styles(text: str, source: Source, icons: dict[str, str]) -> list[Style | None]:
    """How each character of ``text`` is set, taking them off ``source``.

    ``text`` is what the converter made of the characters at the front of
    ``source``: it says the same in the same order, but for the list ornaments
    and line-break hyphens it dropped. A space and the ``- `` of a list item are
    set in nothing, which is ``None``.
    """
    styles: list[Style | None] = [None] * len(text)
    start = len(text) - len(re.sub(r"^ *- ", "", text))
    for match in RENDERED.finditer(text, start):
        while source:
            char, style = source.pop(0)
            if icons.get(char, char) == match.group():
                styles[match.start() : match.end()] = [style] * len(match.group())
                break
            if char not in (BULLET, SUB_BULLET, "-"):
                raise ConversionError(
                    f"{text[:70]!r} reads {match.group()!r} where the page reads {char!r}"
                )
        else:
            raise ConversionError(f"{text[:70]!r} says more than its paragraph")
    return styles


def check_used_up(source: Source, text: str) -> None:
    """Assert that ``text``'s blocks took every character of its paragraph."""
    if source:
        left = "".join(char for char, _ in source)
        raise ConversionError(f"{text[:70]!r} leaves out {left[:70]!r}")


def emphasised(text: str, styles: list[Style | None]) -> str:
    """``text`` with its bold and italics written as markdown.

    A run is one style's characters and the spaces between them, so markers
    never enclose a leading or trailing space, and a run that carries on across
    a line is one run. One with no letter or digit is left plain.
    """
    if "*" in text:
        raise ConversionError(f"{text[:70]!r} prints an asterisk, which is a marker")
    runs: list[tuple[int, int, str]] = []
    for style, marker in MARKERS:
        run: list[int] = []
        for at, set_in in enumerate([*styles, Style.PLAIN]):
            if set_in is None:
                continue
            if set_in & style:
                run.append(at)
            elif run:
                if any(char.isalnum() for char in text[run[0] : run[-1] + 1]):
                    runs.append((run[0], run[-1] + 1, marker))
                run = []

    # The longer of two runs opening together is the outer one.
    out, open_runs = "", []
    runs.sort(key=lambda run: (run[0], -run[1]))
    for at in range(len(text) + 1):
        while open_runs and open_runs[-1][1] == at:
            out += open_runs.pop()[2]
        while runs and runs[0][0] == at:
            run = runs.pop(0)
            if open_runs and run[1] > open_runs[-1][1]:
                raise ConversionError(
                    f"bold and italics overlap without nesting in {text[:70]!r}"
                )
            open_runs.append(run)
            out += run[2]
        out += text[at : at + 1]
    return out


# --------------------------------------------------------------------------
# Markdown assembly
# --------------------------------------------------------------------------

# The unnumbered resolution's run-in label, which counts as a resolution.
NO_RESOLUTION = "If no resolution was reached (each investigator resigned or was defeated)"

# A run-in label opening a paragraph: the scenario's resolutions and intros.
LABEL = re.compile(rf"^({re.escape(NO_RESOLUTION)}|Resolution \d+|Intro \d+):\s*")


@dataclass
class Block:
    # Without markers, which only ``rendered`` writes, so that whatever matches
    # on a block's text matches on the guide's words.
    text: str
    # How each character of ``text`` is set, or None for a block that carries no
    # emphasis: a heading or a note.
    styles: list[Style | None] | None = None
    # The x of the list marker, for a list item; None for anything else.
    marker_x: float | None = None

    def carry_on(self, text: str, styles: list[Style | None]) -> None:
        """Append a paragraph that continues this block's."""
        self.text += " " + text
        self.styles += [None, *styles]

    @property
    def rendered(self) -> str:
        return self.text if self.styles is None else emphasised(self.text, self.styles)


@dataclass
class File:
    name: str
    blocks: list[Block] = field(default_factory=list)

    def add(
        self,
        text: str,
        styles: list[Style | None] | None = None,
        marker_x: float | None = None,
    ) -> None:
        self.blocks.append(Block(text, styles, marker_x))

    @property
    def markdown(self) -> str:
        return "\n\n".join(block.rendered for block in self.blocks).rstrip() + "\n"


def add_body(file: File, text: str, source: Source, x0: float, guide: Guide) -> None:
    """Append a body paragraph, joining it to the list item it continues.

    Two ways a paragraph continues the block before it. It opens mid-sentence,
    lower-case, after a block that did not finish one -- a bullet poppler cut
    in two, or a paragraph running on into the next column. Or it starts at
    the hanging indent of the list item before it, as the four bags' tokens do
    under their sub-bullets and "Without looking…" does under the bullet whose
    icon row it follows.
    """
    previous = file.blocks[-1] if file.blocks else None
    for index, item in enumerate(render_body(text)):
        marker = None
        styles = take_styles(item, source, guide.layout.icons)
        if item.startswith(("- ", "  - ")):
            marker = x0
        elif previous and index == 0:
            hangs = (
                previous.marker_x is not None
                and x0 >= previous.marker_x + guide.continuation_indent
            )
            if hangs or continues(previous.text, item):
                previous.carry_on(item, styles)
                continue
        file.add(item, styles, marker)
        previous = file.blocks[-1]
    check_used_up(source, text)


def assemble(guide: Guide, paras: list[tuple[Para, str]]) -> list[File]:
    files = [File(guide.first_file)]
    boundaries = dict(guide.boundaries)
    found_subheadings = set()
    for para, text in paras:
        level = heading_level(para, guide.layout)
        # Matched in normalised form, written as printed: "…" stays "…".
        key, title = normalise(text), re.sub(r"\s+", " ", text).strip()
        if level and key in boundaries:
            files.append(File(boundaries[key]))
            files[-1].add("# " + title)
        elif level:
            files[-1].add(("# " if not files[-1].blocks else "## ") + title)
        elif key in guide.subheadings:
            files[-1].add("## " + title)
            found_subheadings.add(key)
        elif match := LABEL.match(text):
            files[-1].add("### " + match.group(1))
            source = para_source(para)
            take_styles(match.group(), source, guide.layout.icons)
            body = text[match.end() :]
            files[-1].add(body, take_styles(body, source, guide.layout.icons))
            check_used_up(source, text)
        else:
            add_body(files[-1], text, para_source(para), para.lines[0].x0, guide)

    for title in guide.subheadings:
        if title not in found_subheadings:
            raise ConversionError(f"the subheading {title!r} matches no paragraph")
    return files


def place_notes(guide: Guide, files: list[File]) -> None:
    """Put each transcriber's note after the one block its anchor names."""
    for anchor, note in guide.notes:
        hits = [
            (file, index)
            for file in files
            for index, block in enumerate(file.blocks)
            if normalise(anchor) in normalise(block.text)
        ]
        if not hits:
            raise ConversionError(
                f"the transcriber's note anchored on {anchor!r} matches no "
                "text. The note would silently fall off; fix its anchor."
            )
        if len(hits) > 1:
            raise ConversionError(
                f"the transcriber's note anchored on {anchor!r} matches "
                f"{len(hits)} blocks; lengthen the anchor until it names one"
            )
        file, index = hits[0]
        file.blocks.insert(index + 1, Block(NOTE.format(note)))


# --------------------------------------------------------------------------
# Structure
# --------------------------------------------------------------------------


def labels(file: File, kind: str) -> list[str]:
    """The run-in labels of one kind in a file, in the order they were read.

    The unnumbered "If no resolution was reached" entry counts as a resolution.
    """
    found = [b.text[4:] for b in file.blocks if b.text.startswith("### ")]
    if kind == "Resolution":
        return [
            label
            for label in found
            if label == NO_RESOLUTION or label.startswith("Resolution ")
        ]
    return [label for label in found if label.startswith(kind + " ")]


def check_structure(guide: Guide, files: list[File]) -> None:
    """Assert the orderings a column misread would break.

    Byte-comparing a re-conversion proves only that the converter is
    deterministic. These fail loudly when a column is read out of order:
    resolutions, intros and setup steps each run in a known sequence.
    """
    by_name = {file.name: file for file in files}
    expected = [guide.first_file] + [name for _, name in guide.boundaries]
    for name in expected:
        if name not in by_name:
            raise ConversionError(
                f"{name} was not produced: its opening heading was not found"
            )

    for name, count in guide.resolutions:
        want = [NO_RESOLUTION]
        want += [f"Resolution {n}" for n in range(1, count + 1)]
        got = labels(by_name[name], "Resolution")
        if got != want:
            raise ConversionError(
                f"{name}: resolutions read {got}, expected {want} -- the "
                "columns were read out of order"
            )

    for name, count in guide.intros:
        want = [f"Intro {n}" for n in range(1, count + 1)]
        got = labels(by_name[name], "Intro")
        if got != want:
            raise ConversionError(
                f"{name}: intros read {got}, expected {want} -- the columns "
                "were read out of order"
            )

    steps = [
        int(match.group(1))
        for block in by_name[guide.first_file].blocks
        if (match := re.match(r"(\d+)\. ", block.text))
    ]
    if steps != list(range(1, guide.setup_steps + 1)):
        raise ConversionError(
            f"{guide.first_file}: Campaign Setup steps read {steps}, expected "
            f"1-{guide.setup_steps}"
        )


# --------------------------------------------------------------------------
# Conversion
# --------------------------------------------------------------------------


def convert(guide: Guide) -> dict[str, str]:
    """Convert a guide's committed raw files into one markdown file per part."""
    pages = read_pages(guide.raw_path)
    vocabulary = document_vocabulary(pages)
    prose = body_pages(guide, pages)
    set_styles(guide, prose)
    paras: list[tuple[Para, str]] = []
    for number, lines in enumerate(prose, start=1):
        kept = drop_furniture(lines, number, guide.layout)
        for para, banner in split_page(kept, number, guide.layout):
            text = paragraph_text(para, banner, vocabulary, guide.layout)
            paras.append((para, text))

    files = assemble(guide, paras)
    place_notes(guide, files)
    check_structure(guide, files)

    out = {file.name: file.markdown for file in files}
    out[INDEX] = render_index(guide, files)
    return out


def headings(markdown: str) -> list[tuple[int, str]]:
    return [
        (len(match.group(1)), match.group(2))
        for match in re.finditer(r"^(#{1,3}) (.+)$", markdown, re.MULTILINE)
    ]


def render_index(guide: Guide, files: list[File]) -> str:
    """Index every file and the sections in it, the campaign log included."""
    lines = [
        f"# {guide.title} campaign guide",
        "",
        f"Fantasy Flight's *{guide.title}* campaign guide, converted from the "
        "pinned PDF. See [`../SOURCE.md`](../SOURCE.md) for provenance and for "
        "how the conversion works. Lines marked *[Transcriber: …]* describe "
        "what the page prints as images; they are not the guide's words.",
        "",
    ]
    entries = [(file.name, file.markdown) for file in files]
    log = guide.out_dir / HAND_WRITTEN
    entries.append(
        (HAND_WRITTEN, log.read_text(encoding="utf-8") if log.exists() else "")
    )
    for name, markdown in entries:
        found = headings(markdown)
        title = found[0][1] if found else name
        note = " (transcribed by hand)" if name == HAND_WRITTEN else ""
        lines.append(f"- [{title}]({name}){note}")
        # A ### nests under the ## before it, or under the file if none has
        # come yet, as The Midnight Masks' intros do.
        under_section = False
        for level, text in found[1:]:
            under_section = level == 2 or under_section
            depth = 2 if level == 3 and under_section else 1
            lines.append("  " * depth + f"- {text}")
    return "\n".join(lines).rstrip() + "\n"


# --------------------------------------------------------------------------
# Commands
# --------------------------------------------------------------------------


def cmd_convert(args: argparse.Namespace) -> int:
    guides = GUIDES
    if args.pdf:
        guides = tuple(g for g in GUIDES if Path(g.raw).stem == Path(args.pdf).stem + ".bbox")
        if not guides:
            raise ConversionError(
                f"no guide's geometry is named for {Path(args.pdf).name}; add a "
                "Guide to GUIDES whose raw file is <pdf stem>.bbox.xml"
            )
    for guide in guides:
        if args.pdf:
            sha256 = extract_geometry(Path(args.pdf), guide.raw_path)
            extract_fonts(Path(args.pdf), guide.raw_fonts_path)
            print(f"wrote {guide.raw_path.relative_to(REPO_ROOT)}")
            print(f"wrote {guide.raw_fonts_path.relative_to(REPO_ROOT)}")
            print(f"  pdf sha256 {sha256}")
        files = convert(guide)
        guide.out_dir.mkdir(parents=True, exist_ok=True)
        for path in guide.out_dir.glob("*.md"):
            if path.name not in files and path.name != HAND_WRITTEN:
                path.unlink()
        for name, body in sorted(files.items()):
            (guide.out_dir / name).write_text(body, encoding="utf-8")
        print(f"wrote {len(files)} files to {guide.out_dir.relative_to(REPO_ROOT)}")
    return 0


def verify(guide: Guide) -> list[str]:
    problems: list[str] = []
    files = convert(guide)
    pages = read_pages(guide.raw_path)

    # The index is the converter's own, and notes are the transcriber's.
    converted = [
        NOTE_LINE.sub("", body) for name, body in files.items() if name != INDEX
    ]
    prose = body_pages(guide, pages)
    incomplete = check_completeness(converted, prose, guide.layout)
    if incomplete:
        problems.append(f"pages 1-{len(prose)}: {incomplete}")

    log = guide.out_dir / HAND_WRITTEN
    if not log.exists():
        problems.append(f"{HAND_WRITTEN}: missing; it is transcribed by hand")
    else:
        log_text = NOTE_LINE.sub("", log.read_text(encoding="utf-8"))
        log_page = [pages[guide.log_page - 1]]
        incomplete = check_completeness([log_text], log_page, guide.log_layout)
        if incomplete:
            problems.append(f"{HAND_WRITTEN} against page {guide.log_page}: {incomplete}")

    for name, body in sorted(files.items()):
        path = guide.out_dir / name
        if not path.exists():
            problems.append(f"{name}: missing; re-run convert")
        elif path.read_text(encoding="utf-8") != body:
            problems.append(f"{name}: on disk does not match a fresh conversion")

    on_disk = {path.name for path in guide.out_dir.glob("*.md")}
    for name in sorted(on_disk - set(files) - {HAND_WRITTEN}):
        problems.append(f"{name}: not produced by a fresh conversion; stale file")

    for name in sorted(on_disk):
        body = (guide.out_dir / name).read_text(encoding="utf-8")
        if GLYPH in body:
            problems.append(f"{name}: an unresolved glyph sentinel survived")
        if any(is_private_use(char) for char in body):
            problems.append(f"{name}: a private-use codepoint survived")
    return [f"{guide.directory}/{problem}" for problem in problems]


def cmd_verify(args: argparse.Namespace) -> int:
    problems = [problem for guide in GUIDES for problem in verify(guide)]
    if problems:
        for problem in problems:
            print(f"FAIL {problem}")
        return 1
    print(f"ok: {len(GUIDES)} guide(s) match a fresh conversion and their pages")
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)

    convert_parser = sub.add_parser("convert", help="convert the committed raw files")
    convert_parser.add_argument(
        "--pdf", help="regenerate the raw files from this PDF first"
    )
    convert_parser.set_defaults(func=cmd_convert)

    verify_parser = sub.add_parser("verify", help="re-convert and compare with disk")
    verify_parser.set_defaults(func=cmd_verify)

    args = parser.parse_args(argv)
    try:
        return args.func(args)
    except ConversionError as error:
        print(f"aborted: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
