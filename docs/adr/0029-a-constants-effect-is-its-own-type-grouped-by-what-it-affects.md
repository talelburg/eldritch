# A constant's effect is its own type, grouped by what it affects

Beat Cop 01018's *"You get +1 \[combat\]."* declared on a played ability compiled, and the evaluator rejected it when somebody played the card. *"Gain 1 resource"* declared as a constant compiled and never did anything. Dissonant Voices 01165's *"You cannot play assets or events."* was looked for only among an investigator's own cards, so a location could not have printed it for whoever stands there.

**What a constant does is a `ConstantEffect`, not an `Effect`, grouped by what it affects: investigators, enemies, the location its card is or is attached to, the card itself, or a card it grants abilities to.** Decided in #1085.

- **A constant that affects investigators or enemies says which**, with an audience of its group's own type ([ADR 0006](0006-a-modifier-declares-who-it-reaches.md)). So extra hand slots for an enemy don't compile.
- ***"While you are at …"* and *"while you are engaged with …"* are audiences, never conditions.** `glossary/You_Your.md`: *"Stubborn Detective reads: "While Stubborn Detective is at your location..." This clause identifies "you" as any investigator at his location."*
- **A constant has one condition, whatever its effect,** for a printed *"while …"* or *"during …"* that says whether it is on at all. It is checked last, after the effect and the audience match. [ADR 0014](0014-a-granted-ability-is-a-constant-effect-swept-off-the-board.md) says why, and lists the conditions that would loop.
- **One sweep of the active board decides which constants reach an investigator, an enemy or a location, for every reader.** It is in `engine::abilities_in_effect`. Three constants are read outside it: *"cannot leave play"* is asked of one card about itself; the text-box blank is read off each card's printed front, so a blank can't blank a blanker; and a grant is collected from each card's printed abilities ([ADR 0014](0014-a-granted-ability-is-a-constant-effect-swept-off-the-board.md)), since the sweep reads what a card has been granted. A blank's audience is decided by the sweep's own check, and the condition of all three is too.
- **A constant's modifier has no duration, and an executed one has no audience.** The constant's lasts while its card is in play. The executed `Effect::Modify` changes the ability's controller, for as long as its `ModifierScope` says.

## Considered options

**Keeping constants in `Effect`, marked "never executed",** was the starting point. The evaluator needed an arm to reject each one, and a mistake waited for a game to find it.

**An audience field on each variant that needs one** was rejected because a variant without the field still implies an audience, which its reader has to know. Modifiers and the blank named theirs and everything else meant the controller, so each new card reaching past its controller would have changed another variant and its reader.

**One audience on every constant** was rejected because most pairings mean nothing: extra hand slots for each enemy, a movement block on an investigator, *"cannot leave play"* for whoever is here. Grouping gives each kind only the audiences it can have.

## Consequences

**`Stat` is still shared,** so *"+2 shroud"* on an investigator compiles and never matches.

**A constant the engine marks or names by card instance must be on one.** An additional action and a first-each-round surcharge are marked used by instance, and a play from the discard pile names the instance that permits it. A location, an enemy, an act and an agenda are no instance, so the engine panics on one there. A test in `crates/cards/src/lib.rs` proves no card in the corpus does it. The marks are not keyed by `AbilitySource` instead, as usage limits are addressed ([ADR 0010](0010-an-activation-names-an-ability-source.md)): `Act` and `Agenda` name *the current one*, so a new act would inherit the old one's mark.

*Folded: #699.*
