# Phase 10 — Dunwich + iteration

## Status

⏳ **planned**; the phase is not yet scoped. One issue has shipped ahead of
the scoping — a DSL primitive that reached its two-consumer bar on Core cards and
was milestoned here because the cards that need it *nested* are Dunwich's.

## Goal

Full Core + Dunwich coverage; ongoing polish.

## Issues

| Order | Issue | State |
|---|---|---|
| — | [#716](https://github.com/talelburg/eldritch/issues/716) — "place N doom on the current agenda" earns a DSL primitive | ✅ [PR #731](https://github.com/talelburg/eldritch/pull/731) |
| — | [#609](https://github.com/talelburg/eldritch/issues/609) — promote `Condition::Native` to declarative vocab on the second consumer | ⏳ trigger fired (Lita 01117); waits on Dunwich consumers |
| — | [#653](https://github.com/talelburg/eldritch/issues/653) — Aloof is unmodelled (Whippoorwill 02090) | ⏳ |
| — | [#673](https://github.com/talelburg/eldritch/issues/673) — base-value replacement (Duke 02014, Strange Solution 02263/02264) | ⏳ unblocked by ADR 0005 |
| — | [#821](https://github.com/talelburg/eldritch/issues/821) — conditional movement blocks: a constant can carry a condition, but no `Condition` says the ones they print (the Train Car and Engine Car backs, 02167–02177) | ⏳ needs-design |
| — | [#577](https://github.com/talelburg/eldritch/issues/577) — play-cost representation conflates X cost, no cost and negatives (02010) | ⏳ |
| — | [#1087](https://github.com/talelburg/eldritch/issues/1087) — enemy engagement as a settle check, not a trigger list (Aloof) | ⏳ |
| — | [#574](https://github.com/talelburg/eldritch/issues/574) — enemy fight/evade `—` ingested as 0 (Yog-Sothoth 02323) | ⏳ |
| — | [#579](https://github.com/talelburg/eldritch/issues/579) — the rest of the corpus ingestion-gaps umbrella | ⏳ |
| — | [#648](https://github.com/talelburg/eldritch/issues/648) — a victory-point card that is neither an enemy nor a location | ⏳ |
| — | [#1133](https://github.com/talelburg/eldritch/issues/1133) — Amnesia 01096 with two weaknesses in hand (a rules call) | ⏳ |
| — | [#1794](https://github.com/talelburg/eldritch/issues/1794) — the five spawn clauses still refused (Thrall 02086, Lupine Thrall 02095, Emergent Monstrosity 02183, Crazed Shoggoth 02295, Interstellar Traveler 02329) | ⏳ |
| — | [#1691](https://github.com/talelburg/eldritch/issues/1691) — vendor the Dunwich Legacy campaign guide, before the phase is scoped | ⏳ |

## Open questions

⏳ **Scoping TBD.** When Phase 9 closes, file:

- **The Dunwich Legacy campaign module.** Eight scenarios: Extracurricular Activity, The House Always Wins, The Miskatonic Museum, The Essex County Express, Blood on the Altar, Undimensioned and Unseen, Where Doom Awaits, Lost in Time and Space.
- **Dunwich card implementations.** Substantial volume — hundreds of cards across the cycle. Per the project's "no manual-resolution fallback" rule, every card a player wants to use needs an implementation; the deck-import gate enforces this. Iterative.
- **Encounter sets specific to Dunwich.** New encounter sets per scenario.
- **New DSL primitives surfaced by Dunwich cards.** Some Dunwich cards will need primitives that Core didn't (conditional `Effect::If` consumers with richer predicates; etc.). `#716` is the first of these to land: the doom-placement clause nests inside a `Seq` / `ChooseOne` / `If` on Saracenic Script 02240 and Blood on the Altar 02195, which a card-local native tag cannot do.
- **Doom on enemies.** `#792` (phase 9). *"Place 1 doom on each [[Cultist]] enemy in play"* (01120) and *"on each [[Criminal]] enemy at your location"* (02082) target an enemy. `Effect::PlaceDoom` places doom on an enemy, `ForEach` over an `EnemyScope` covers *"each"*, `EnemyTarget::Nearest` covers the Easy / Standard side of 01120, which prints *"Place 1 doom on the nearest [[Cultist]] enemy."*, and `check_doom_threshold` counts it, so what is left is the two cards.
- **Polish backlog.** Whatever rough edges Phases 5–9 left. UX improvements, error-message tweaks, performance.
- **CI strictness expansion.** Add test coverage gates?

## Dependencies

- All prior phases. This is the endgame for the POC.

## What "done" looks like

A friend group can pick any investigator from Core + Dunwich, build a legal deck on arkham.build, import it, and play through any Core or Dunwich Legacy scenario. The Dunwich Legacy campaign can be played start-to-finish. The simulator becomes a credible "play Arkham Horror with my friends online without owning the cards" experience.

## Beyond Phase 10

Out of scope for the POC; revisit only if the project grows past friends-only:

- The Path to Carcosa (later cycle).
- The Forgotten Age, Circle Undone, etc.
- 2026 Chapter 2 Core Set (new investigators, new mechanics — separate game generation).
- Revised Core Set (functionally identical to original Core; would just be a card-code remap).
- The new-format Investigator Expansion / Campaign Expansion split.
- Public hosting, account self-service, abuse handling.
- Mobile UX.

These all stay deferred until they're concretely needed, per the "build to a 'make game night work' bar" posture.
