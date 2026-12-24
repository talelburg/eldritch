# Phase 9 — Campaign + Night of the Zealot

## Status

🟡 **in progress** (2026-12-19): step 1 is under way. The plan came out of the phase's wayfinder ([#1629](https://github.com/talelburg/eldritch/issues/1629)), whose closed tickets hold the reasoning behind every decision. The [milestone query](https://github.com/talelburg/eldritch/milestone/10) is authoritative for what is open.

## Goal

A group plays the three Night of the Zealot scenarios as one campaign, across several sessions and deploys, upgrading their decks from arkham.build in between.

## Issues, in order

The steps are in order. Within a step the order is top to bottom unless the step says otherwise, and each issue's blockers on GitHub are exact. An issue that says **Needs `/to-spec` first** is more than one PR.

### 1. A scenario starts and ends in the engine

First, because The Midnight Masks' setup reads the log, and because the one `FORMAT_VERSION` bump strands every stored game, which costs least now.

| Issue | State |
|---|---|
| [#75](https://github.com/talelburg/eldritch/issues/75) — the campaign record: log, trauma, experience, bag, and the next scenario | ✅ PR #1693 |
| [#1659](https://github.com/talelburg/eldritch/issues/1659) — a scenario starts from one inputs value, and the engine runs its setup; the format bump | ✅ PR #1702 |
| [#766](https://github.com/talelburg/eldritch/issues/766) — the engine runs a resolution and counts experience; The Gathering's are recorded | ✅ PR #1707 |
| [#1141](https://github.com/talelburg/eldritch/issues/1141) — lethal damage and horror at once: the investigator chooses the trauma | ✅ PR #1713 |
| [#1062](https://github.com/talelburg/eldritch/issues/1062) — Hospital Debts 01011's 2 fewer experience | ✅ PR #1714 |

### 2. A campaign of The Gathering, playable

At the end of this step a group can play The Gathering as a campaign with imported decks. The campaign page then names The Midnight Masks as next, with Start disabled until it is built, and the campaign goes on after a later deploy.

| Issue | State |
|---|---|
| [#1660](https://github.com/talelburg/eldritch/issues/1660) — a scenario carries its name and map cells | ✅ PR #1715 |
| [#1661](https://github.com/talelburg/eldritch/issues/1661) — a campaign has the link: one lobby, Begin campaign, a game under it per Start | ✅ PR #1723 |
| [#1662](https://github.com/talelburg/eldritch/issues/1662) — decks are imported from arkham.build; the default decks go | ✅ PR #1731 |
| [#1663](https://github.com/talelburg/eldritch/issues/1663) — a finished scenario's result is stored, and the next Start copies it | ✅ PR #1736 |
| [#1664](https://github.com/talelburg/eldritch/issues/1664) — the campaign page: ready marks, joining and leaving, Lita's offer | ✅ PR #1744 |
| [#1673](https://github.com/talelburg/eldritch/issues/1673) — the first seven XP cards, so that a first upgrade can be played | ✅ PR #1749 |

Then in any order, as their blockers allow:

| Issue | State |
|---|---|
| [#1665](https://github.com/talelburg/eldritch/issues/1665) — abandon an unfinished game, and the unresumable-game notice | ✅ PR #1750 |
| [#1666](https://github.com/talelburg/eldritch/issues/1666) — update a deck from arkham.build | ✅ PR #1755 |
| [#1667](https://github.com/talelburg/eldritch/issues/1667) — the resolution overlay | ✅ PR #1759 |
| [#1668](https://github.com/talelburg/eldritch/issues/1668) — the introduction overlay | ✅ PR #1765 |
| [#1760](https://github.com/talelburg/eldritch/issues/1760) — the campaign introduction on the campaign page | ✅ PR #1766 |
| [#1761](https://github.com/talelburg/eldritch/issues/1761) — the guide's text leaves out the encounter-set icons and the words that point to them | ✅ PR #1768 |
| [#1767](https://github.com/talelburg/eldritch/issues/1767) — the guide's bold and italics, as printed; before #1684 | ✅ PR #1769 |
| [#1669](https://github.com/talelburg/eldritch/issues/1669) — the campaign log drawer | ✅ PR #1770 |
| [#1670](https://github.com/talelburg/eldritch/issues/1670) — the home page lists campaigns | ✅ PR #1772 |
| [#1771](https://github.com/talelburg/eldritch/issues/1771) — after Resolution 3, Lita can join any living investigator, used or not | ✅ PR #1773 |
| [#1671](https://github.com/talelburg/eldritch/issues/1671) — an ended campaign's page is its chronicle | ✅ PR #1774 |
| [#1672](https://github.com/talelburg/eldritch/issues/1672) — a dev campaign, created from JSON under `--dev-auth` | ✅ PR #1777 |
| [#1063](https://github.com/talelburg/eldritch/issues/1063) — taboo versions (Elusive 01050, Dr. Milan Christopher 01033) | ✅ PR #1781 |

### 3. Shared effects and rules

Each missing effect lands with its first one or two real cards. The groups don't depend on each other, except where a blocker says so.

| Issue | State |
|---|---|
| [#1647](https://github.com/talelburg/eldritch/issues/1647) — a reference card is a card module; symbols can run natives | ✅ PR #1782 |
| [#1138](https://github.com/talelburg/eldritch/issues/1138) — one `EnemyScope` for choosing, counting and for-each | ✅ PR #1783 |
| [#1085](https://github.com/talelburg/eldritch/issues/1085) — constants get their own type ([ADR 0029](../adr/0029-a-constants-effect-is-its-own-type-grouped-by-what-it-affects.md)) | ✅ PR #1789 |
| [#679](https://github.com/talelburg/eldritch/issues/679) — a constant with a condition | ✅ PR #1789 |
| [#699](https://github.com/talelburg/eldritch/issues/699) — usage limits on any card | ✅ PR #1792 |
| [#670](https://github.com/talelburg/eldritch/issues/670) — spawn lines | ✅ PR #1793 |
| [#792](https://github.com/talelburg/eldritch/issues/792) — doom on any card (Acolyte 01169, Wizard of the Order 01170) | ✅ PR #1798 |
| [#575](https://github.com/talelburg/eldritch/issues/575) — spawn clauses cut at a period; one PR with #578 | ⏳ |
| [#578](https://github.com/talelburg/eldritch/issues/578) — duplicate location names, and location quantity | ⏳ |
| [#1648](https://github.com/talelburg/eldritch/issues/1648) — the nearest enemy | ⏳ |
| [#138](https://github.com/talelburg/eldritch/issues/138) — surge and peril ingested | ⏳ |
| [#1060](https://github.com/talelburg/eldritch/issues/1060) — one way to draw an encounter card | ⏳ |
| [#139](https://github.com/talelburg/eldritch/issues/139) — peril enforced | ⏳ |
| [#1652](https://github.com/talelburg/eldritch/issues/1652) — an effect that waits until after the test | ⏳ |
| [#1654](https://github.com/talelburg/eldritch/issues/1654) — a skill test inside another waits | ⏳ |
| [#1649](https://github.com/talelburg/eldritch/issues/1649) — move to a location | ⏳ |
| [#1650](https://github.com/talelburg/eldritch/issues/1650) — move and spend clues | ⏳ |
| [#1651](https://github.com/talelburg/eldritch/issues/1651) — add an enemy to the victory display; heal an enemy | ⏳ |
| [#1655](https://github.com/talelburg/eldritch/issues/1655) — defeat reads modified health and sanity | ⏳ |
| [#1656](https://github.com/talelburg/eldritch/issues/1656) — Dodge before an attacker's Forced | ⏳ |
| [#1031](https://github.com/talelburg/eldritch/issues/1031) — a cost that pauses: discard N cards | ⏳ |
| [#1131](https://github.com/talelburg/eldritch/issues/1131) — prey lines | ⏳ |
| [#1658](https://github.com/talelburg/eldritch/issues/1658) — encounter sets ingested | ⏳ |
| [#862](https://github.com/talelburg/eldritch/issues/862) — the four difficulties | ⏳ |

### 4. The other 15 XP cards

In any order. With #1673 these are all 22, finished before the checkpoint.

| Issue | State |
|---|---|
| [#1674](https://github.com/talelburg/eldritch/issues/1674) — add uses: 01026, 01070 | ⏳ |
| [#1675](https://github.com/talelburg/eldritch/issues/1675) — harm to the card as a cost: 01028, 01082 | ⏳ |
| [#1676](https://github.com/talelburg/eldritch/issues/1676) — Police Badge 01027 | ⏳ |
| [#1100](https://github.com/talelburg/eldritch/issues/1100) — losing actions: the investigator picks which, after Police Badge | ⏳ |
| [#572](https://github.com/talelburg/eldritch/issues/572) — effects that last a turn or a phase | ⏳ |
| [#1677](https://github.com/talelburg/eldritch/issues/1677) — the cards that use them: 01042, 01068, 01085 | ⏳ |
| [#1678](https://github.com/talelburg/eldritch/issues/1678) — one gap each: 01029, 01040, 01041, 01055, 01056, 01083 | ⏳ |
| [#1653](https://github.com/talelburg/eldritch/issues/1653) — Grotesque Statue 01071 | ⏳ |

### 5. The Midnight Masks

| Issue | State |
|---|---|
| [#1679](https://github.com/talelburg/eldritch/issues/1679) — extra decks, with act 01123 | ⏳ |
| [#1680](https://github.com/talelburg/eldritch/issues/1680) — an agenda with an enemy on its back: The Masked Hunter | ⏳ |
| [#1681](https://github.com/talelburg/eldritch/issues/1681) — the locations | ⏳ |
| [#1682](https://github.com/talelburg/eldritch/issues/1682) — the Cult of Umôrdhoth | ⏳ |
| [#1683](https://github.com/talelburg/eldritch/issues/1683) — the remaining encounter cards | ⏳ |
| [#1684](https://github.com/talelburg/eldritch/issues/1684) — setup, reference card and resolutions: playable | ⏳ |

**Checkpoint.** Once The Midnight Masks is playable, the 2026-12-14 architecture review's cards 01 to 05 are judged on it, in a comment on [#1488](https://github.com/talelburg/eldritch/issues/1488). The Devourer Below is sliced after that.

### 6. The Devourer Below

Coarse on purpose. The design is settled; the card work is cut into tickets after the checkpoint.

| Issue | State |
|---|---|
| [#1685](https://github.com/talelburg/eldritch/issues/1685) — acts and agendas, Vengeance Awaits 01145 included | ⏳ |
| [#1686](https://github.com/talelburg/eldritch/issues/1686) — the locations | ⏳ |
| [#652](https://github.com/talelburg/eldritch/issues/652) — Massive | ⏳ |
| [#1687](https://github.com/talelburg/eldritch/issues/1687) — Umôrdhoth 01157 and Umôrdhoth's Wrath 01158 | ⏳ |
| [#1688](https://github.com/talelburg/eldritch/issues/1688) — the four Agents sets | ⏳ |
| [#1689](https://github.com/talelburg/eldritch/issues/1689) — setup, reference card and resolutions; the campaign ends | ⏳ |

### Any time

None waits on a step above, and each is needed by the step named.

| Issue | State |
|---|---|
| [#1159](https://github.com/talelburg/eldritch/issues/1159) — Trapped 01108's reverse discards the enemies in the Study (a bug today) | ⏳ |
| [#1082](https://github.com/talelburg/eldritch/issues/1082) — cards drawn during a reaction window (a bug today) | ✅ PR #1745 |
| [#1099](https://github.com/talelburg/eldritch/issues/1099) — Mind over Matter's log line (a bug today) | ⏳ |
| [#765](https://github.com/talelburg/eldritch/issues/765) — `is_unique` ingested, for #1679 and #1657 | ✅ PR #1746 |
| [#1657](https://github.com/talelburg/eldritch/issues/1657) — uniqueness enforced, for step 4 and #1673 | ✅ PR #1747 |
| [#1130](https://github.com/talelburg/eldritch/issues/1130) — the order of weaknesses drawn together, for #1673 | ✅ PR #1748 |
| [#1646](https://github.com/talelburg/eldritch/issues/1646) — a test can reveal another token, for #862 | ⏳ |
| [#1026](https://github.com/talelburg/eldritch/issues/1026) — one effect on many targets is one moment, for step 6 | ✅ PR #1712 |
| [#649](https://github.com/talelburg/eldritch/issues/649) — the order of play and attack of opportunity, for step 6 | ⏳ |

### At the end

| Issue | State |
|---|---|
| [#1690](https://github.com/talelburg/eldritch/issues/1690) — the phase-9 close sweep | ⏳ |

## Open questions

None is open.

ADRs and the amendments to them land with their code, and each issue names its own. The phase's new ones include the stored result ([ADR 0027](../adr/0027-a-finished-scenario-stores-its-result-and-the-record-its-players-left.md)) and constants ([ADR 0029](../adr/0029-a-constants-effect-is-its-own-type-grouped-by-what-it-affects.md)).

## Dependencies

- Phase 7 (The Gathering): the first scenario.
- Phase 8 (multiplayer + auth): accounts, the lobby and the assignment of investigators, which a campaign takes over from a game.

## What "done" looks like

A friend group plays the three scenarios through, at a difficulty they chose, with imported decks upgraded in between. A deploy between sessions loses nothing. What each scenario did to the log, the investigators and the chaos bag shapes the next one, and the finished campaign can be read back as a chronicle.
