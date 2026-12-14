# Phase 9 — Campaign + Night of the Zealot

## Status

⏳ **planned**; not yet ordered. Issues milestoned here are deferrals
whose first consumer is Midnight Masks / Devourer content or the deck-import gate
(the [milestone query](https://github.com/talelburg/eldritch/milestone/10) is
authoritative): #75 (campaign log), #138/#139 (Surge / Peril), #575/#578 (spawn-clause and
location-index pipeline bugs, p1 — Ruth Turner 01141 is refused on a parser
bug), #670 (the non-`Specific` spawn shapes and the spawning investigator's
choice among valid locations — first consumers Acolyte 01169, Wizard of the Order
01170 and The Masked Hunter 01121b, all Midnight Masks), #792 (doom on a card in
play, and the phase-boundary forced scan that reaches it — 01169/01170 again), #577 (play-cost representation), #579 (ingestion-gaps
umbrella), #679 (conditional constant modifiers — Screeching Byakhee 01175),
#765 (`is_unique` / `permanent` / `restrictions` ingestion, p1 — deck import
cannot validate without them), #766 (The Gathering's resolution fidelity: agenda
01107's act-conditional back, act 01110's R1/R2 choice), #699 (usage limits on a
location, act or agenda ability — eight Night of the Zealot location abilities
print a limit), #783 (the deckbuilding validator, for imported decks), #862 (difficulty
selection: the four chaos bags and the reference card's Hard/Expert face), #1062
(Hospital Debts 01011's "2 fewer experience" Forced, waiting on experience),
#1063 (an imported deck's taboo list applied to card text, Elusive 01050 first),
#1100 (losing actions: the investigator picks which additional actions go, first
reachable through another investigator's Police Badge 01027), #1131 (unrecognised
prey clauses ingested silently as `Prey::Default`), #1133 (Amnesia 01096 with two
weaknesses in hand), #1138 (a `Quantity` counting enemies at a location, so The
Gathering's skull is read live — The Midnight Masks 01120 and The Devourer Below
01142 count over the board too), #1141 (simultaneously lethal damage and horror:
the investigator chooses the trauma). The next architecture review (#1145 step 5)
runs before this phase is scoped.

## Goal

Full Night of the Zealot campaign with deck import + progression.

## Decisions made

From the 2026-05-01/02 strategy phase:

- **Campaign log** is a typed `enum Fact { LitaJoined, GhoulPriestKilled, PrisonersSaved(u8), … }` — compile-time safety; scenarios can't read or write a fact that doesn't exist or has the wrong shape.
- **A campaign module is the top-level orchestrator:** scenario sequence + branching rules (`next_scenario(prev, resolution, log) -> Option<ScenarioId>`), between-scenario flows (deck upgrades, weakness draws, side stories), investigator persistence (decks, XP, trauma, alive/dead/insane).
- **Campaign state stored as snapshots** — XP, decks, campaign log, trauma, surviving investigators. Changes slowly, between scenarios. The fine-grained action log lives at the scenario level. Each campaign record links to N scenario records.
- **Deckbuilder: don't build one. Import + own.** Players build decks on arkham.build (or ArkhamDB) — already comfortable for the user's group, and deckbuilding rules (faction restrictions, level caps, taboo, customizable, parallel investigators) are arkham.build's problem.
- **Eldritch fetches deck data at import**, validates every card has an implementation (this is the gate that enforces "unimplemented = unplayable"), and stores a snapshot.
- **From import onward, Eldritch's copy is canonical** — story modifications (Lita joins, story weakness added) are applied to Eldritch's snapshot directly.
- **Between scenarios, players re-import** an updated arkham.build URL; Eldritch diffs the new deck against (old + persistent story mods) and validates.
- **Skip XP-cost validation at friends-only scale** — trust players to upgrade honestly, same as at a physical table.

## Open questions

⏳ **Scoping TBD.** When the phase is scoped, file:

- **`Fact` enum scoping.** Every Night of the Zealot fact needs an enum variant. Audit the campaign rules to enumerate them.
- **Campaign module structure.** Trait + impl, or function-table, or plain Rust module per campaign?
- **Deck importer.** Read arkham.build / ArkhamDB JSON; parse into `Vec<CardCode>`; validate every code has an implementation; reject otherwise. UX for "your deck has unimplemented cards" — list them by name.
- **Story modifications.** When Lita joins, she's added as a permanent ally to the investigator's deck snapshot. Storage model: a "persistent story-asset" list per investigator-per-campaign.
- **Weakness draws between scenarios.** Some campaign step adds a basic weakness; the player draws one (or the engine assigns one). Determinism via the campaign-level RNG.
- **Trauma model.** Physical / mental trauma carry over between scenarios; affect max-health / max-sanity at scenario setup. Storage.
- **Per-scenario XP awards.** Each Night of the Zealot scenario's resolution carries an XP delta.

## Dependencies

- Phase 7 (The Gathering) — the first scenario.
- The other two Night of the Zealot scenarios (The Midnight Masks, The Devourer Below) need scenario modules implementing the same patterns.
- Phase 8 (multiplayer + auth) — accounts, the lobby and assignment are in place. Phase 8 has no group entity, so a campaign carries its own roster from scenario to scenario (#1214).

## What "done" looks like

A friend group plays through the full Night of the Zealot campaign — three scenarios, with deck upgrades between, weakness draws, story branching based on resolutions. The campaign log records every load-bearing fact; the post-campaign state is queryable.
