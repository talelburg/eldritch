# Phase 9 — Campaign + Night of the Zealot

## Status

⏳ **planned** (2026-12-17); not yet scoped. The issues milestoned here are deferrals whose first consumer is The Midnight Masks or The Devourer Below, deck import, or campaign play; the [milestone query](https://github.com/talelburg/eldritch/milestone/10) is authoritative. The 2026-12-14 architecture review's roadmap ([#1488](https://github.com/talelburg/eldritch/issues/1488), step 4) is what scopes it.

## Goal

Full Night of the Zealot campaign with deck import + progression.

## Issues

| Issue | State |
|---|---|
| [#75](https://github.com/talelburg/eldritch/issues/75) — campaign log and scenario sequencing; rewritten from the wayfinder's outcome | ⏳ |
| [#138](https://github.com/talelburg/eldritch/issues/138) — structured parsing of the surge / peril keywords | ⏳ |
| [#139](https://github.com/talelburg/eldritch/issues/139) — Peril enforcement: cross-investigator interaction blocked | ⏳ |
| [#574](https://github.com/talelburg/eldritch/issues/574) — enemy fight/evade `—` ingested as 0 | ⏳ |
| [#575](https://github.com/talelburg/eldritch/issues/575) — spawn-clause parse cuts at the first period (Ruth Turner 01141 refused), p1 | ⏳ |
| [#578](https://github.com/talelburg/eldritch/issues/578) — location name→code index keeps the last duplicate; location quantity dropped, p1 | ⏳ |
| [#579](https://github.com/talelburg/eldritch/issues/579) — corpus ingestion-gaps umbrella | ⏳ |
| [#611](https://github.com/talelburg/eldritch/issues/611) — the remaining hand-rolled engaged-enemy reads go through one reader | ⏳ |
| [#652](https://github.com/talelburg/eldritch/issues/652) — Massive cannot be represented (Umôrdhoth 01157) | ⏳ |
| [#670](https://github.com/talelburg/eldritch/issues/670) — the non-`Specific` spawn shapes and the spawning investigator's choice (Acolyte 01169, Wizard of the Order 01170, The Masked Hunter 01121b) | ⏳ |
| [#679](https://github.com/talelburg/eldritch/issues/679) — a conditional constant modifier is skipped by the modified-value sweep (Screeching Byakhee 01175) | ⏳ |
| [#699](https://github.com/talelburg/eldritch/issues/699) — usage limits on a location, act or agenda ability | ⏳ |
| [#765](https://github.com/talelburg/eldritch/issues/765) — ingest `is_unique`, `permanent` and deck restrictions, p1 | ⏳ |
| [#766](https://github.com/talelburg/eldritch/issues/766) — The Gathering's resolutions record nothing: trauma, the log, Lita Chantler | ⏳ |
| [#783](https://github.com/talelburg/eldritch/issues/783) — deckbuilding validator for imported decks (question K) | ⏳ |
| [#792](https://github.com/talelburg/eldritch/issues/792) — doom on an enemy, counted toward the agenda (01169, 01170) | ⏳ |
| [#862](https://github.com/talelburg/eldritch/issues/862) — difficulty selection: the four chaos bags and the reference card's face | ⏳ |
| [#1031](https://github.com/talelburg/eldritch/issues/1031) — a harm cost on an [action] ability resolves before attacks of opportunity | ⏳ |
| [#1060](https://github.com/talelburg/eldritch/issues/1060) — surge and peril for every encounter draw | ⏳ |
| [#1062](https://github.com/talelburg/eldritch/issues/1062) — Hospital Debts 01011's "2 fewer experience" Forced | ⏳ |
| [#1063](https://github.com/talelburg/eldritch/issues/1063) — an imported deck's taboo list applied to card text (Elusive 01050 first) | ⏳ |
| [#1085](https://github.com/talelburg/eldritch/issues/1085) — constant abilities get their own payload type | ⏳ |
| [#1100](https://github.com/talelburg/eldritch/issues/1100) — losing actions: the investigator picks which additional actions go | ⏳ |
| [#1131](https://github.com/talelburg/eldritch/issues/1131) — unrecognised prey clauses ingested silently as the default | ⏳ |
| [#1133](https://github.com/talelburg/eldritch/issues/1133) — Amnesia 01096 with two weaknesses in hand (a rules call) | ⏳ |
| [#1138](https://github.com/talelburg/eldritch/issues/1138) — a `Quantity` counting enemies at a location (The Gathering's skull; 01120, 01142) | ⏳ |
| [#1141](https://github.com/talelburg/eldritch/issues/1141) — simultaneously lethal damage and horror: the investigator chooses the trauma | ⏳ |

## Ordering

TBD: the wayfinder below settles the design, and the plan it produces owns the order.

## Open questions

**Phase 9 is a `/wayfinder` phase.** The architectural questions below are unresolved, so it does not open with `/grill-with-docs` (the review's Gate Y). Each question names the record it answers to where one binds it; the options and a recommendation for each are under its letter in the [2026-12-14 review's gates](https://talelburg.github.io/eldritch/architecture-review-2026-12-14.html#gates).

### Architectural, in dependency order

- **C — What a campaign is, and what its link names.** The group finishes The Gathering; The Midnight Masks is next. Is there an id above the scenario's game, and where does a campaign's roster live? Phase 8 has no group entity. Answers to [ADR 0024](../adr/0024-a-lobby-is-separate-rows-until-start-and-the-assignment-sits-beside-the-stored-game.md): *"A `games` row still means "started and loadable"."*
- **A — How the carry between scenarios is stored.** Trauma, the campaign log and experience cross from one game to the next. Trauma is starting harm, not a lower maximum (`glossary/Campaign_Play.md`): *"For each physical trauma an investigator has, that investigator begins each subsequent scenario in the campaign with 1 damage."* Mental trauma is the same with horror: *"that investigator begins each subsequent scenario in the campaign with 1 horror."* Refines [ADR 0022](../adr/0022-a-stored-game-is-its-inputs-and-a-checked-log.md); answers the open question in the forward-compatibility register's [entry 4.5](../audits/2026-08-14-chapter-1-forward-compatibility.md).
- **B — Who owns the campaign log's type.** Act 01146's reverse reads *"each enemy recorded in your Campaign Log under "Cultists Who Got Away,""*, and reverses live in `cards`, below `scenarios`. Answers to the crate layering ([`architecture.md`](../agents/architecture.md)).
- **G — Whose chaos bag it is.** The campaign guide's setup says *"Assemble the campaign chaos bag"*, and The Devourer Below's resolution adds a token *"for the remainder of the campaign"* ([`campaign_setup.md`](../../data/campaign-guides/night-of-the-zealot/campaign_setup.md), [`the_devourer_below.md`](../../data/campaign-guides/night-of-the-zealot/the_devourer_below.md)). Bears on #862.
- **E — Where scenario setup runs, and what it takes as input.** With 2 to 4 players, The Midnight Masks' setup spawns Acolytes, and its ruling reads *"Acolyte's **Forced** ability triggers during setup"* (<https://arkhamdb.com/card/01169>). Setup also takes the seed, roster, carry-in and difficulty.
- **F — Who runs a resolution.** The Gathering's Resolution 3 reads *"If the lead investigator was killed, choose an investigator to earn the Lita Chantler card."* Answers to [ADR 0013](../adr/0013-a-resolution-point-is-a-printed-effect.md); #766 is its first consumer.
- **D — Where per-source state lives.** Doom on Acolyte 01169, a location's "Limit once per turn". Answers to [ADR 0010](../adr/0010-an-activation-names-an-ability-source.md); #792 and #699 are its consumers.
- **H — The format bump.** Difficulty, trauma, log facts and the fingerprint's new zones each change a stored game's creation inputs. Answers to ADR 0022: *"no converter is written until real games exist to convert"*, and real games exist since phase 8.

### Smaller, settled one at a time

- **K — Import validation.** #783 is a deckbuilding validator; [`product-decisions.md`](../product-decisions.md) leaves deckbuilding rules to arkham.build.
- **L — Who fetches an imported deck.** The server by URL, as `product-decisions.md` says, or the player pasting an export.
- **M — Unspent experience.** Shown as earned, or tracked by diffing imported decks. #1062 needs the earned number either way.
- **R — Between-scenario steps.** Resolution text, the log, re-import and weakness draws as prompts, or as lobby-style commands.
- **V — What the campaign's sequence returns.** Dunwich's Quiet Halls 02042 reads *"If Extracurricular Activity is the first scenario in the campaign"*: the opening pair is a choice, though Night of the Zealot never exercises it.
- **Weakness draws between scenarios.** How a draw stays deterministic, given that seating draws from the game's seed.
- **Story assets.** Where a story asset earned in one scenario (Lita Chantler) is kept for the investigator's later decks.

### Rules calls for the maintainer

- **J — Revealing another token.** The Devourer Below's elder thing. The rules print *"Reveal another token"* for bless, curse and frost (`glossary/Chaos_Tokens.md`), but not for a scenario symbol, so whether both tokens' modifiers and effects apply is a ruling.
- **W — Amnesia with two weaknesses in hand (#1133).** The ruling covers one weakness.

## Dependencies

- Phase 7 (The Gathering) — the first scenario.
- The other two Night of the Zealot scenarios (The Midnight Masks, The Devourer Below) need scenario modules implementing the same patterns.
- Phase 8 (multiplayer + auth) — accounts, the lobby and assignment are in place. Phase 8 has no group entity; where a campaign's roster lives is question C.

## What "done" looks like

A friend group plays through the full Night of the Zealot campaign — three scenarios, with deck upgrades between, weakness draws, story branching based on resolutions. The campaign log records every load-bearing fact; the post-campaign state is queryable.
