# Arkham Horror LCG Campaign Guides

Fantasy Flight's campaign guides, converted from the pinned PDFs into
verbatim markdown, one directory per campaign. A guide is the source for
everything about a campaign that is not printed on a card: each scenario's
intro and setup, its "DO NOT READ" resolutions and what each one records in
the Campaign Log, the chaos bag for each difficulty, and the Campaign Log
sheet itself. Start at a campaign's `README.md`, which indexes every file and
every section in it.

Card text lives in [`../arkhamdb-snapshot`](../arkhamdb-snapshot); procedural
rules live in [`../rules-reference`](../rules-reference). The guide says what
a scenario does, not how the game runs. Where the Official FAQ's *Campaign
Guide Errata* ([`../official-faq/Notes_and_Errata.md`](../official-faq/Notes_and_Errata.md))
amends a guide, the errata win. It has no entries for Night of the Zealot,
so that guide's text stands as printed.

See the project-level directive in [`CLAUDE.md`](../../CLAUDE.md) for when to
consult this material and how to cite it.

## Source

### `night_of_the_zealot_campaign_guide.pdf`

- **Source URL:** <https://images-cdn.fantasyflightgames.com/filer_public/8d/30/8d308b73-92f1-4b1e-aa7f-ce39e8d79786/night_of_the_zealot_campaign_guide.pdf>
- **Publisher:** Fantasy Flight Games
- **Pulled:** 2026-06-11
- **PDF sha256:** `132bb78a2c70245d2aa8037bab39784f42431b01c02ffa9d5b44d2edc10e13fb`
- **Covers:** The Gathering, The Midnight Masks, The Devourer Below; the
  Night of the Zealot campaign setup, including the Easy, Standard, Hard and
  Expert chaos bags on p. 1; the Campaign Log sheet on p. 8.

Vendored in-repo rather than referenced by URL because Fantasy Flight's
`filer_public` CDN has restructured several times; a stable local copy beats a
link that may rot. Same rationale as `../rules-reference`. There is no
upstream commit to pin, so provenance is the URL, the pull date and the hash.

## What is committed

```
night_of_the_zealot_campaign_guide.pdf               the publisher's artifact, pinned
raw/night_of_the_zealot_campaign_guide.bbox.xml      the page geometry the converter reads
raw/night_of_the_zealot_campaign_guide.fonts.xml     the font runs it reads beside it
night-of-the-zealot/*.md                             the conversion
```

**The two `raw/` files are the converter's actual input**, both exactly as
poppler wrote them. The geometry is `pdftotext -bbox-layout` output: every word
on every page with its bounding box, and nothing about how it is set. The font
runs are `pdftohtml -xml -i -zoom 1 -noroundcoord` output: the same text again,
each run of it marked bold or italic, at the geometry's scale. Committing them
is what makes the conversion reproducible on a machine with no poppler
installed, since poppler's output is not stable across versions. The PDF is
kept as the pinned original, which any question about the conversion's fidelity
is settled against. Nobody should read it in normal work; that is what the
markdown is for.

## Layout

```
night-of-the-zealot/
  campaign_setup.md            everything before Part I: the opening narrative,
                               Campaign Setup steps 1-4 with the four chaos
                               bags, and "The Campaign Log"
  the_gathering.md             Part I
  expanded_campaign_rules.md   experience, and trauma, death and insanity
  the_midnight_masks.md        Part II
  the_devourer_below.md        Part III, with "The End…or Is It?", which is
                               printed at its end
  campaign_log.md              the Campaign Log sheet, p. 8, transcribed by hand
  README.md                    generated index of files and sections
```

Files split at the guide's own headings, in the guide's own order, which is
why `expanded_campaign_rules.md` comes between Parts I and II. Within a
scenario, `## Setup` and `## DO NOT READ` are the guide's headings, and each
resolution and intro is a `###` heading cut from its run-in label:
*"Resolution 1: You nod and allow…"* becomes `### Resolution 1` followed by
the paragraph. The unnumbered *"If no resolution was reached (each
investigator resigned or was defeated)"* entry gets a heading of its own the
same way.

**`campaign_log.md` is written by hand** because p. 8 is a form, not prose:
its labels are scattered over a photographed sheet, and the scenario names
are set in a script face at an angle that poppler reads as `ios r a n Sce`.
The sheet's field labels and headings keep the page's own capitalisation,
and the space a player writes in is left blank. The four investigator panels
are a four-column table, so each label appears four times, as printed.
`convert` never writes it, but `verify` checks its words against p. 8
(below).

**Bold and italics are written as markdown**, `*italic*` and `**bold**`, one
inside the other where the guide does so: `**Easy (*I want to experience the
story*):** +1, …`. Punctuation is inside or outside the markers as its own font
says, which differs between lines that otherwise read alike: *"your house is
still standing."* has an italic full stop under no resolution and an upright one
under Resolutions 2 and 3. Headings carry no emphasis, those cut from a bold
run-in label included, and `campaign_log.md` carries none. A search for a phrase
can be interrupted by a marker, so search for a shorter one if it finds nothing.

## How the conversion works

`scripts/ffg-campaign-guide.py`, standard library only. `convert` reads the
committed raw files; `convert --pdf <pdf>` regenerates both first and is the
only path that needs poppler. It builds on `scripts/ffg_geometry.py`, the
document-independent core it shares with the Official FAQ's converter
(`../official-faq/SOURCE.md` describes that core). What is here is each
guide's own, as one `Guide` value: its measurements, icon map, file split,
structure counts and transcriber's notes. The Dunwich guide would be a
second `Guide`, not a second converter.

The guide is two columns on pp. 2–7, and a plain `pdftotext` reads them
line by line across both, so a "DO NOT READ" box comes out interleaved with
the setup beside it. The converter works from geometry instead:

- **Columns** are found by projecting body-height words onto the x axis and
  looking for a band no word occupies. The gutter on pp. 1, 4 and 6 is only
  9.0pt, from x=265.5 to 274.5, so the threshold is 6pt rather than the FAQ's
  9.
- **Lines are cut at the gutter, word by word.** Poppler joins words from
  both columns into one line in several places: p. 1's *"The Ghouls Hunger…"*
  and *"Campaign Setup"* are one line to it, and so are p. 4's *"Trauma,
  Death, and Insanity"* and *"balance was maintained"*. Each fragment is
  given to its own column.
- **The cover title is a banner.** *"Campaign Guide"* and *"NIGHT OF THE
  ZEALOT"* are centred across the gutter. They are read before the columns
  and become one heading, its two lines joined by an em dash. A line crossing
  the gutter anywhere but the top of a page aborts the run.
- **Card thumbnails are left out.** P. 5's suggested-placement diagram is
  nine location cards printed as images, and their card text is in the text
  layer at 1.8–4.4pt, read row by row across three cards at a time. Lines
  under 6pt are dropped on p. 5, and from the completeness check too. The
  diagram is described in a transcriber's note instead (below). A line that
  small on any other page aborts the run.
- **Headings are found by line height.** Body text is 11.2–11.5pt, a bullet
  line 13.7pt (its ornament is taller than the text), a sub-bullet 12.5pt,
  and *"until the end of the scenario"* 13.9pt. Section headings are 16.3pt
  (*"Setup"*, *"The Campaign Log"*), 18.3pt (*"Suggested Location
  Placement"*) and 18.6pt (*"DO NOT READ"*, *"Campaign Setup"*, and *"Setup"*
  on p. 6); a part title is 20.9pt and the cover title 23.2pt. The thresholds
  are 15.0 and 20.0. The two subheadings of *Expanded Campaign Rules*,
  *"Earning and Spending Experience"* and *"Trauma, Death, and Insanity"*,
  are bold at body size, so line height cannot find them. They are listed in
  the converter, and one that matches no paragraph aborts the run.
- **List markers.** The bullet ornament arrives as `Æ Æ` and the sub-bullet
  as `= =`, each pair one marker, and they become `- ` and `  - `. A
  paragraph starting at least 4pt right of the list marker before it
  continues that item: the bags' tokens under each difficulty, and
  *"Without looking at the chosen encounter set…"* under the bullet whose
  icon row it follows.
- **Closing punctuation.** Poppler reads p. 4's *"speak of,”"* as two words,
  `of` and `,”`, at an ordinary word gap. A space before `,` `;` `:` `!` `?`
  `”` `)`, or before a `.` with no digit after it, is dropped. The rule is
  this converter's, not the shared core's: the Official FAQ's geometry has
  words opening with `)`, `…”` and `.38`, and its conversion is left as it
  was verified.
- **Emphasis.** The font runs are joined to the geometry line by line, and by
  character within a line, because some words mix styles, such as an italic
  *standing* with an upright full stop. A run belongs to the line whose middle
  is nearest its own. Of the 471 lines on pp. 1–7, thumbnails left out, 397 are
  spelled alike in both files. In 73 the geometry doubles the list marker, and
  in 1, p. 4's *"red‑haired"*, it has a non-breaking hyphen where the runs have a
  plain one. **A line that differs in any other way aborts the run**, as does a
  font run on no line. An emphasised run with no letter or digit in it is left
  plain, such as the lone italic comma on p. 4, and bold and italics that overlap
  without nesting abort, since neither can be written as markdown. The markers go
  in last, so everything above matches on the text without them.
- **Furniture.** The page number (y=516.1 on pp. 2–7) and p. 8's photocopy
  and copyright footer are dropped, and only those: anything else below the
  threshold aborts the run.

## Identifying the icons

The guide's chaos-token icons are private-use codepoints, and these six are
the only private-use codepoints in its text layer. They come in the same
order as the Official FAQ's U+F25B–U+F260 (`../official-faq/SOURCE.md`,
"Identifying the icons").

Each bag on p. 1 ends with the same six symbols, in the codepoint order
F217B, F217B, F217C, F2180, F217D, F217F. The Standard bag was hand-copied
from the rendered page before this conversion existed, as `[skull], [skull],
[cultist], [tablet], [auto-fail], [elder sign]`, and is the bag
`crates/scenarios/src/the_gathering.rs` builds. Reading the two side by side
settles five codepoints.

| Codepoint | Token | How it was settled |
| --- | --- | --- |
| U+F217B | `[skull]` | first and second of the six, twice in every bag |
| U+F217C | `[cultist]` | third |
| U+F2180 | `[tablet]` | fourth |
| U+F217D | `[auto_fail]` | fifth |
| U+F217F | `[elder_sign]` | sixth |
| U+F217E | `[elder_thing]` | in no bag. It appears once, in The Devourer Below's *"Add 1 ␣ chaos token to the chaos bag for the remainder of the campaign."* on p. 6, which was rendered at 300 dpi and shows the elder thing's tentacled glyph. It is also the one codepoint the FAQ's order leaves for it |

So the Standard bag reads `+1, 0, 0, –1, –1, –1, –2, –2, –3, –4, [skull],
[skull], [cultist], [tablet], [auto_fail], [elder_sign]`. **An unmapped
private-use codepoint aborts the conversion**, as does a gap between two words
wide enough to have held a glyph poppler dropped. The guide has none.

## Transcriber's notes

Some printed content is not transcribed. The encounter-set icons have no text
layer. The card thumbnails on p. 5 do: their card text is in it at
1.8–4.4pt, and is left out deliberately, because card text is cited from
[`../arkhamdb-snapshot`](../arkhamdb-snapshot), not from the guide. Rather
than leave a silent gap, the converter places a note, rendered as a marked
block:

```
> *[Transcriber: …]*
```

The notes describe what is printed and add no rules. Each is keyed to an
anchor string and placed after the one block containing it. An anchor
matching no block, or more than one, aborts the run, so a note cannot quietly
fall off. The completeness check ignores them.

| File | Anchored after | What it describes |
| --- | --- | --- |
| `the_gathering.md` | the encounter-sets bullet | the row of six encounter-set icons, named by the sets the bullet lists |
| `the_midnight_masks.md` | the encounter-sets bullet | the row of five encounter-set icons |
| `the_midnight_masks.md` | the Cult of Umôrdhoth bullet | its one encounter-set icon |
| `the_midnight_masks.md` | *"Suggested Location Placement for “The Midnight Masks”"* | the nine locations, by name and position in the 3×3 grid, read off the cards' title bars |
| `the_devourer_below.md` | the encounter-sets bullet | the row of five encounter-set icons |
| `the_devourer_below.md` | the four Agents sets' bullet | the row of four encounter-set icons, printed before *"Without looking…"* |

`campaign_log.md` carries its own notes, written by hand: the checkboxes and
arrows of the Scenarios list, and the blank space the form leaves to write in.

## Verification

```sh
python3 -I scripts/ffg-campaign-guide.py verify
```

It re-runs the conversion from the committed raw files and byte-compares every
generated file, and it fails on any glyph sentinel or private-use codepoint
left in any file in the directory. It then checks **completeness**: every
alphanumeric character in pp. 1–7's geometry appears in the generated files,
and vice versa. Furniture and thumbnails are left out of the geometry, and the
index and transcriber's notes out of the conversion. `campaign_log.md` is
checked the same way against p. 8 alone.

`convert` aborts rather than writing when the structure a column misread
would break does not hold:

- each scenario's resolutions read "If no resolution was reached" first, then
  The Gathering 1–3, The Midnight Masks 1–2 and The Devourer Below 1–3;
- The Midnight Masks' intros read 1–3, and no other scenario has any;
- Campaign Setup's steps read 1–4;
- every file exists, which means every part title was found.

The two-column pages, 2–7, were also read against the rendered PDF, and so was
the emphasis on pp. 1–7. How a full stop is set is too small to see there, and
rests on the font runs.

## Refreshing

A guide does not change once printed, so this is for adding a guide or
re-pinning one.

1. Download the PDF into this directory and record its URL, pull date and
   sha256 above.
2. For a new guide, add a `Guide` to `GUIDES` in
   `scripts/ffg-campaign-guide.py`, measuring its constants against the
   geometry rather than copying them.
3. Convert, which regenerates the geometry and the font runs under `raw/`:

   ```sh
   python3 -I scripts/ffg-campaign-guide.py convert --pdf data/campaign-guides/<file>.pdf
   ```

   It needs `pdftotext` and `pdftohtml` (both poppler-utils) on PATH. An abort names what it could
   not place: treat it as a signal to update the converter, not to work
   around it.
4. Transcribe the guide's Campaign Log sheet by hand into `campaign_log.md`.
5. Verify, and read the two-column pages against the rendered PDF.

To re-run after changing the converter, drop the flag: `convert` alone reads
the committed raw files and needs no poppler.

## Attribution

The text is Fantasy Flight Games'. Vendored here for offline, verbatim
citation in a friends-scale hobby project; see
[`docs/product-decisions.md`](../../docs/product-decisions.md) for the standing
posture on third-party content.
