# A resolution point is a printed effect, not a card datum

[ADR 0012](0012-a-scenario-ends-at-a-resolution-point-or-at-none.md) made a scenario's ending a resolution point or none, and stored the point a terminal card invokes as a flat field: `Act.resolution` and `Agenda.resolution`, both `Option<ResolutionId>`. That works for a reverse whose entire printed content is `(→R#)`. It cannot express a reverse that decides.

The Gathering has one of each, and they are the corpus's only two terminal cards. Agenda 3, **They're Getting Out!** (01107), `back_text` verbatim (`data/arkhamdb-snapshot/pack/core/core_encounter.json`):

> - If the investigators are at Act 1 or 2, they are trapped inside the house as the ghouls tear them apart. **(→R3)**
> - If the investigators are at Act 3, they barely escape with their lives, allowing the ghouls to run rampant. Each investigator that has not resigned is defeated and suffers 1 physical trauma.

Two branches, and **only the first carries a resolution point.** Act 3, **What Have You Done?** (01110), asks instead:

> The lead investigator must decide (choose one):
> - It was never much of a home. Burn it down! **(→R1)**
> - This hell-pit is my home! No way are we burning it! **(→R2)**

One branches on board state, the other on a player's choice. A field can hold neither, so the engine held `Some(ResolutionId::new(3))` and `Some(ResolutionId::new(1))` — latching R3 on a doom-out the card does not print it for, and making R2 unreachable.

**So a resolution point is a printed effect on the card's reverse, like every other thing printed on a reverse.** `Effect::ReachResolution(u8)` is a `card-dsl` primitive; `Act.resolution` and `Agenda.resolution` are deleted; and a card is **terminal because it is the last card in its deck**, which is a structural fact the deck already carries rather than a flag a card could carry wrongly.

```rust
// card-dsl — a bare u8, because card-dsl has no workspace dependencies
// and ResolutionId lives in game-core. Converted at the evaluator.
Effect::ReachResolution(u8)
```

This is the mechanism both branches needed, built once. On it, 01107's reverse is an `Effect::If` over a card-local `Condition::Native` reading `act_index` (#809), and 01110's is an `Effect::ChooseOne` of two `ReachResolution`s (#775). Neither needs a second theory of what a reverse is — which is the whole argument for building the mechanism before either card fix.

**It also un-skips a step the engine was skipping.** `check_doom_threshold` (`crates/game-core/src/engine/dispatch/act_agenda.rs`) read the field and latched the ending *instead of* advancing, so a terminal agenda never emitted `AgendaAdvanced`, never paused on #558's advance-flip acknowledge, and never fired its reverse as an ability — while agendas 01105 and 01106 did all three. A terminal agenda now takes the same `AdvanceReverse` path as every other one, and the ending is latched by the reverse it fires. At the table you flip the agenda and read its back; the player has to see *which* branch fired, because one kills them at R3 and the other kills them at no resolution at all.

**Why the DSL gets a new variant here, when `standards-engine.md` says to wait for two consumers.** It has two on day one — 01107 and 01110 — and every future scenario's terminal cards behind them. More to the point, this is not a variant *added* for a card; it is where a deleted `GameState` field went. The threshold exists to stop the DSL's shape being fixed around a sample of one, and a primitive that replaces engine state for every scenario in the game is the opposite case.

**What stays native, and why.** 01107's act-3 branch is a card-local native: a defeat-and-trauma effect has exactly one consumer, so it fails the DSL-primitive threshold. It defeats *"Each investigator that has not resigned"* with one exit, `NativeCx::defeat_investigators`, then has each suffer the trauma in player order.

**Everyone a moment defeats is defeated together**, enemies, investigators and assets alike, through one engine function, `defeat::defeat_together`: a deal's defeats, a card ability's, and a lone enemy's, investigator's or asset's. `glossary/Priority_of_Simultaneous_Resolution.md`: *"the effect resolves simultaneously upon all affected entities."* With an enemy among them it first announces the defeat, whose `when` cell finds them all still there ([ADR 0008](0008-a-triggering-condition-resolves-inside-its-own-sequence.md)). Then the enemies leave play, every investigator's status changes, and only then do the investigators' elimination steps run, in player order, with step 6's no-remaining-players check once at the end. The surviving investigators' assets go last. So the lead passes once, to someone the moment leaves in the game, and a freed enemy never engages someone it took out.

**`Effect::ForEach` stays a one-after-another walk**, for bodies whose intermediate state nobody can observe. The two that can be observed are resolved together by what owns them: simultaneous harm is the deal's ([ADR 0009](0009-damage-is-assigned-then-placed.md)), and simultaneous defeat is the defeat's.

**A defeat by card ability is neither killed nor insane.** Its cause is `EliminationCause::CardAbility`, and it leaves the investigator `Status::Defeated` like every other defeat, on the strength of `glossary/Defeat.md`: *"An investigator might also be defeated by a card ability."* Killed and insane are not defeats, because the same entry makes those the consequences of *trauma* — *"Taking trauma may cause an investigator to be **killed** or driven **insane**"* — and 01107's investigators take one physical trauma, which is the first step on that track rather than the end of it. That entry is also why the card prints its trauma clause at all: trauma follows automatically only *"In campaign play, an investigator that is defeated by taking damage equal to his or her health suffers 1 physical trauma."*, and this defeat is not by damage.

The act-3 branch then reaches its ending by the rules' own route rather than by a shortcut that happens to agree with them: with nobody left, the elimination latches `NoResolution` for `glossary/Elimination.md` step 6, *"If there are no remaining players, the scenario ends."* And *"that has not resigned"* is `player_order`, which lists only the investigators still `Active`.

## When the objective and the last elimination are one moment

**The table chooses between the objective and "no resolution".** Solo at act 3, Roland's Dynamite Blast 01024 defeats both him and the Ghoul Priest. The card's ruling: *"you can decide which resolution you resolve, since you both accomplished the objective and were defeated. That said, because you were defeated, you still must suffer 1 physical trauma."* (<https://arkhamdb.com/card/01024>) So the elimination's `NoResolution` waits until the `at` cell of the defeat has resolved, the cell act 01110's objective fires in. If an objective on the current act or agenda would fire there with nobody left, the lead is asked "Resolve the objective" or "No resolution" first ([ADR 0019](0019-every-prompt-names-who-answers-it.md) has who that is). Taking the objective runs it as printed, 01110's R1/R2 choice included. With anyone left nothing is asked.

**It waits for any enemy's pending defeat**, not only for a moment that holds both. Roland's shot brings an objective enemy to its limit, and its own *"when defeated"* horror defeats him before it leaves play. No source covers that, and the ruling's reason applies: *"since you both accomplished the objective and were defeated"*. No implemented card reaches it.

**An objective that reaches no resolution point leaves the scenario at `NoResolution`**, so a terminal act resolved with nobody left is not the malformed data `advance_reverse::finalize` asserts against. Nor is a terminal agenda that a *"when defeated"* ability's doom advances while everyone still `Active` has a pending defeat of their own: the scenario ends once that defeat has resolved.

## Who runs the resolution

**The effect names the ending, and the engine carries it out, as the scenario's last step.** What an ending means is in the campaign guide, not on the card: Resolution 1's *"In your Campaign Log, record that your house has burned to the ground."* So each scenario module has one function, `ScenarioModule::resolution`, which is handed the ending and a `ResolutionCx` and carries out the guide's lines in printed order, as `setup` does for the board. It changes the game only through the engine's exits, the one way to write the campaign record. The `ScenarioEnd` frame's driver (`scenario_end::drive`) runs it, in this order:

1. The *"when the game ends"* abilities.
2. `Event::ScenarioResolved` announces the ending, and each victory-point location that qualifies goes to the victory display.
3. The scenario's resolution, as one effect ([ADR 0021](0021-an-effect-resolves-in-full-before-its-consequences.md)), its exits in program order ([ADR 0020](0020-a-native-resolves-in-program-order.md)).
4. Experience is counted, once everything the resolution raised has resolved.

**The engine counts the victory display, so a resolution lists only its bonuses and penalties.** The Gathering's endings print *"Each investigator earns experience equal to the Victory X value of each card in the victory display"* except Resolution 3, which prints no experience line and still counts it: `glossary/Campaign_Play.md`'s *"Each investigator earns experience equal to the total victory value of all cards in the victory display plus or minus any bonuses or penalties indicated by the campaign guide for that resolution"* is the general rule. The count goes into the **scenario result** beside the campaign record, as one line per victory card and one per adjustment, so a player can see why they earned what they did, and only the total goes into the record. The total is floored at 0 once, over all the lines: a penalty followed by a bonus earns the same as the two reversed.

**An exit only a resolution prints is a method of `ResolutionCx`**, as `offer_card` and `kill_investigator` are, so a card's native that calls it doesn't compile. **Adjusting experience has one version for a resolution and one for a card's native**, because Hospital Debts 01011 prints one: *"You earn 2 fewer experience for this scenario."* `ResolutionCx::adjust_experience` names its line after the resolution, and `NativeCx::adjust_experience` after the card whose effect is resolving, which the engine reads from the effect's origin, so a card can't name the wrong one. A card's adjustment waits in the scenario result until the count, so it is kept when its investigator is eliminated early.

**Victory locations after the *"when the game ends"* abilities is our call.** `glossary/Victory_Display_Victory_Points.md` places the locations *"At the end of a scenario"*, no source orders the two, and no Core card can tell the difference.

**It runs in the drive loop, so it can pause.** An exit that deals harm waits for the player's assignment, the exits after it wait behind that, and the game isn't over until they have run. The resolution itself can't ask: one that returns a request for input is `Rejected`, as a setup is. No ending in Night of the Zealot asks anything, so the ability to ask waits for the first that does.

**A number the guide doesn't print is `Rejected`**, rather than ending the game with nothing recorded. A scenario with no module has no resolution to run, and still counts experience.

## Considered options

**Keep the field and add a scenario-module hook** — `ScenarioModule::resolution_for(deck, index, &GameState) -> Option<ResolutionId>`, a function pointer the latch site consults. Expresses 01107's board-state branch and nothing else: a hook consulted at the latch site cannot ask the lead investigator a question, so 01110 would still need a second mechanism. Widening the field to `ResolutionPoint::Fixed(id) | Conditional(tag)` fails the same way.

**Keep the field as the unconditional shorthand, and let a conditional card carry an effect instead.** Terminality still derived from deck position, every terminal card still flips and fires its reverse; the ending latched by the field *or* by a `ReachResolution` on the reverse. This was the cheap option and it was close. It leaves **two ways a resolution point can be latched**, with nothing preventing a card from carrying both and the field silently losing the first-writer-wins race — and it makes "is this card's ending in the data or in the code?" a question every future scenario author has to ask per card. Rejected for one source of truth, knowing the price.

**Only 01107 changes; every other terminal card keeps latching immediately.** Cheapest by far — one card, no sweep. Rejected because it hands the advance-flip fidelity to exactly the card being fixed and denies it to 01110 and to every scenario after, which is an inconsistency the next author inherits without being told why.

## Consequences

**The sweep is the cost, and it was known before the decision.** 104 construction sites across 38 files carried `resolution:` — 83 `None` (mechanical deletion) and 21 `Some`, against only 3 read sites. The 21 are the real work: each is a fixture whose point is *"this card is terminal, so reaching it ends the scenario"*, and under this ADR a card reaches a resolution point only via an ability from the card registry. Nine of them are **in-crate `game-core` unit tests**, which cannot reach the corpus by crate direction. They are served by one synthetic terminal card there, composed into game-core's test registry and into each mock's `abilities_for` the way `metadata_for_test_inv` is, rather than by relocating tests or by pointing fixtures at real corpus codes that a snapshot bump could move.

**Terminal cards now emit `AgendaAdvanced` / `ActAdvanced` before the ending latches**, so any test asserting an exact event sequence across a terminal advance changed. `advance_reverse::finalize`'s past-the-end assertion is replaced by its inverse: a terminal card does not bump the cursor, and the ending must be latched by the time it finishes — so a terminal card that reaches no `ReachResolution` and leaves someone playing fails loudly instead of silently running off the end of the deck.

**The mechanism changes nothing but the advance-flip.** Everything else above that touches the defeat cause, the status, or trauma belongs to 01107's reverse, the `Effect::If` in `crates/cards/src/impls/theyre_getting_out.rs`, so a card's ending changes in that card's module, never in the mechanism.

**Physical trauma is the card's to give, not the ending's.** The act-3 branch calls the engine's trauma exit once per investigator, as Cover Up 01007 does for mental trauma. The exit adds it to the investigator's entry in the campaign record and emits `Event::TraumaSuffered`, whether or not they are still in the scenario. So an ending that reaches no resolution point still leaves its trauma behind.

ADR 0012's substance is untouched — the ending shape, the `u8`, and the deliberate omission of the invoking deck all stand — so this ADR refines it rather than superseding it.

---

*Folded: #1038, #1067, #75, #1704, #1705, #1706, #1709, #1710, #1711, #1062.*
