# Every prompt names who answers it

Take a two-seat Gathering in which Daisy Walker 01002 and Agnes Baker 01004 are both in the Hallway when The Barrier 01109 advances. Its reverse ends *"Spawn the set-aside Ghoul Priest in the Hallway."*, and Ghoul Priest 01116 prints *"**Prey** - Highest [combat]."* Both investigators print combat 2. `glossary/Prey.md` settles the tie: *"if multiple investigators are tied in meeting these instructions, the lead investigator may decide among them"*. Neither card has rulings (`data/arkhamdb-faq/no-rulings.txt`).

So the engine has to ask someone, and it had no answer to *whom*. Every prompt frame's payload knew who must answer it, and every `InputRequest` dropped that. The engine also did not model the lead: the first Active investigator in the seating (`GameState::seating`) stood in for them, and that one proxy was read both as "the lead" and as "first in player order".

**So every prompt names its responder, and the lead investigator is game state.**

## Who answers

Each prompt kind names one of three responders, read from its frame:

| Responder | Prompt kinds |
|---|---|
| **One named investigator** | the open turn; a substitution; a slot make-room discard; an additional-action choice; a damage distribution; an attack-order pick; a hand-discard cost; an effect's choice (its controller, except a tie the lead settles; a search's choice, the investigator whose deck it searches); a forced acknowledge (its candidate's controller); a drawn encounter card's acknowledge (the investigator who drew it); which legal location a drawn enemy spawns at (the investigator who drew it); each skill-test commit prompt (its committer: each helper at the performer's location, then the performer); the order of the test's ST.7 results (the performer); the skill test's result pause (the performer); a share of a group clue spend on an act advance (its contributor); which trauma a defeat by damage and horror at once gives (the defeated investigator, though eliminated); the head of the mulligan, hand-size and encounter-draw queues |
| **The lead** | hunter direction ties; engagement ties; which of its tied prey an enemy spawns engaged with; which of the enemies tied for nearest an effect lands on; the turn choice; the advance acknowledge; the order of a 2+ forced run; the order of two or more delayed effects or waiting tests due at the same moment; starting the scenario's setup |
| **Several answerers** | reaction windows and framework Fast windows. Each option names the investigator it is offered to. |

**The engine checks every answer against its responder.** An answer names the investigator answering. One named investigator or the lead accepts only that investigator, several answerers accept an investigator holding an offered option, and a pick may name only options offered to the investigator answering or to no one in particular. Anything else is rejected before the frame resumes, on replay as live. Which account may answer for an investigator is the live game's check, not the engine's.

**The lead answers every group decision.** `glossary/Lead_Investigator.md`: *"If there are ever multiple valid options for a choice or decision that must be made (for example, a hunter enemy that could move in two different directions), the lead investigator is the final arbiter in choosing among those options."* `glossary/Priority_of_Simultaneous_Resolution.md` gives the forced run's order to the same seat: *"If two or more forced abilities (including delayed effects) would resolve at the same time, the lead investigator determines the order in which the abilities resolve."* The delayed effects it names are why the lead, not the performer, orders the effects that waited on a test. A waiting test is ordered among them: what makes it wait is a rule rather than its card, but it comes due at the same moment. The lead is resolved to an investigator wherever the engine knows one, so a host never re-derives it, and the wire still says that the lead is the one deciding.

**A reaction belongs to the investigator it is offered to**, the triggerer under [ADR 0018](0018-one-trigger-scan-walks-the-whole-board.md)'s reachability. `glossary/You_Your.md`: *"When resolving a triggered ability ([fast], [reaction], or [action] ability), "you/your" refers to the investigator triggering the ability."* **A commit belongs to the committer.** Each other investigator at the performer's location who could commit is asked in turn, in player order, and answers their own prompt; the performer answers last. **A share of a group clue spend belongs to its contributor** the same way: the contributors are asked in player order with the investigator who started the advance last, each only where more than one amount keeps the advance affordable, and the one who started it covers the rest.

**In a several-answerer window, each investigator owns their options and passes separately**, and the window closes once every answerer has passed or nothing remains. Appendix II gives the window no single owner: *"Players may use [free] triggered abilities in these windows."* A pass names who passed, since every answer does, and the window records it: the passed investigator's options leave the prompt, and the rest keep their ids. **Any option resolved in the window clears every recorded pass**, so a pass means "done unless something changes". The rules leave that case open: `glossary/Reaction_Opportunities.md` says only *"It is only after all investigators have passed their reaction opportunity that the game moves forward."* The forced run is the lead's to order and cannot be passed.

**What a prompt asks, and who answers it, is one exhaustive function of its frame**, with no wildcard arm, so a new prompt frame kind does not compile until it is classified. Push sites do not assemble requests, and the host-facing outcome is built from the top frame. That is what lets every prompt be shown again, and what lets a native that reaches a framework prompt simply return, with the prompt surfacing after it (#1139).

It also closes the `PickMultiple` hand-index convention, under which the request carried no options and a host read `OptionId(i)` as index `i` of a hand the request never named. With two hands on the table that was every hand at once. A subset pick carries its candidates as anchored options plus how many may be picked, as [ADR 0011](0011-the-engine-names-the-surface-a-prompt-renders-on.md) already requires of a single pick.

## The lead and player order

**The lead is a creation input, defaulting to the first seat.** Appendix III step 3: *"Choose one of those investigators to be the lead investigator for this game."* It is not a setup prompt, because the players have made the choice before the game exists, and it is not random. `glossary/Lead_Investigator.md`'s fallback, *"If they cannot agree on a choice, a lead investigator is chosen at random"*, never arises: the creation input is the choice the players agreed on.

**Player order is the seating rotated to start at the lead**, Active investigators only. `glossary/In_Player_Order.md`: *"the lead investigator performs his or her part of the sequence first, followed by the other players in clockwise order."* Mythos 1.4's draws, Enemy 3.3's attacks, the Upkeep draws and resources, mulligan, hand size, an "each investigator" effect and the Prey tie's candidate list all walk it.

**Investigation 2.2's turns are the lead's choice, not a walk.** Appendix II 2.2: *"The investigators may take their turns in any order. The investigators choose among themselves who (among the investigators) will take this turn, and making this choice begins that investigator's turn."* That is a group decision, so the lead answers it. While two or more Active investigators have not yet taken a turn this phase, the lead picks among them, listed in player order. One left waiting takes their turn unasked, so a solo game never sees the choice. A stored two-seat game whose log has no answer to the choice fails replay with `PromptChanged`, and [ADR 0022](0022-a-stored-game-is-its-inputs-and-a-checked-log.md) keeps it as `Unresumable`.

**The stored lead never changes after creation, and "the lead" is derived from it**: the first Active investigator in player order, so an eliminated lead is replaced by the next investigator after them. That is a flagged stand-in for `glossary/Lead_Investigator.md`'s *"If the lead investigator is eliminated, the remaining players (if any) choose a new lead investigator."* At two seats there is nobody else to choose, so the stand-in is exact there. Revisit it when three or more seats exist.

Deriving the replacement rather than rewriting the field is what keeps a player-order walk stable. Seat 2 is the lead, so the order is `[2, 1]`, and seat 2 is defeated by an attack during Enemy 3.3. Rewrite the stored lead to seat 1 and the rotation becomes `[1, 2]`, where seat 2 has no successor, so seat 1's enemies never attack. With the field fixed the rotation stays `[2, 1]`, seat 1 attacks next, and seat 1 is also the lead.

**Once nobody is left, the lead is whoever led last.** The campaign guide still rewards them: The Gathering's no-resolution entry prints *"The lead investigator earns the Lita Chantler card"*. `glossary/Elimination.md` step 5 passes the role only to *"the remaining players (if any)"*, so the last investigator standing keeps it: Roland leads and resigns, then Daisy is defeated, and Daisy led last.

**When one effect eliminates everyone who was left, whoever led when it began led last.** One effect is one card's text resolving ([ADR 0021](0021-an-effect-resolves-in-full-before-its-consequences.md)), and the outermost counts when effects nest. A defeat of several at once notes the lead before any of them leaves ([ADR 0013](0013-a-resolution-point-is-a-printed-effect.md)), so They're Getting Out! 01107's *"Each investigator that has not resigned is defeated"* never depends on the seating. An effect that takes investigators out one after another would, without this rule. Two enemies attacking in turn are two attacks, not one effect, so there the second investigator defeated led last. An enemy's attack is its own even when it interrupts an effect: the Ghoul Priest 01116's Retaliate against a failed Fight isn't part of the Fight, so what the investigator fought with doesn't decide who led last.

Nothing on the board says who led last, so the engine notes it, in a second field beside the stored lead, before each effect begins and before each elimination outside one. `engine::the_lead` still answers nobody. `engine::the_lead_or_last` is for what is still asked once everyone is out: the resolution, a group decision that surfaces after the last elimination, and the ★ on a finished game.

**A forced ability on the act or agenda binds to whoever led last, until the scenario ends.** One blast defeats Roland and the Ghoul Priest, and act 01110's *"If the Ghoul Priest is Defeated, advance."* still resolves, so its reverse needs someone to ask. Once the scenario has ended with nobody left it binds nobody, or a doom or an advance would follow the end of the game. A location's or an enemy's ability keeps `the_lead`.

**Whoever led last also chooses between that objective and "no resolution"** ([ADR 0013](0013-a-resolution-point-is-a-printed-effect.md)). The ruling covers only a solo game, so for a group this is our reading: the choice gets one clear owner, the one who led when the effect began.

## A group the ability names is not the lead

**An ability that names who may act is offered to that group, not to the lead.** The Barrier 01109's objective: *"When the round ends, investigators in the hallway may, as a group, spend the requisite number of clues to advance."* `glossary/Costs.md` scopes a group cost the same way: *"each investigator (or each investigator in the group defined by the ability) may contribute to paying the cost."* The lead's *"final arbiter in choosing among those options"* breaks ties among options. It does not let a lead in the Parlor act for a group in the Hallway that they are not part of.

The mechanism is an act or agenda reaction's eligibility, with no new DSL primitive, since `docs/agents/standards-engine.md`'s threshold wants two consumers and 01109 is the only act or agenda reaction in the corpus. The trigger scan tries the investigators in player order and binds the first whose candidate passes the matcher and the initiation gate. 01109's eligibility holds only for the first investigator in the Hallway in player order. An ability that names no group passes on the first try, so it goes to the lead as before.

**The cost is a fall-through.** An act or agenda reaction whose eligibility fails for the lead for any other reason is offered to the next investigator in player order rather than to nobody. 01109's other condition, that the Hallway can afford the clues, fails for every investigator alike, so no corpus card pays this cost. A card whose eligibility depends on who is asked, for a reason other than naming a group, is where this mechanism is reconsidered.

## Who "you" is for a constant with no controller

**"You" is the controller of the recipient**: the card being granted to, or the investigator whose value is being modified. An investigator controls themselves. A modifier on an enemy binds no "you", and a condition that needs one does not hold. `glossary/You_Your.md`: *"If an ability contains a clause identifying whom it is targeting, "you/your" in that ability refers to those investigators."*

This is [ADR 0014](0014-a-granted-ability-is-a-constant-effect-swept-off-the-board.md)'s answer for grants, extended to every constant, so that two readers answer *"does this constant apply"* the same way. The condition is on the constant (`ConstantAbility::condition`), not on each effect. A location binds no "you" either, so a movement block's condition can't be about the mover.

## Considered options

**Rotate the seating at creation so the lead is its first entry**, and keep the first-active proxy. It is the smallest change, but it makes the lead field redundant with `seating[0]`: two sources of truth for one fact.

**A declarative `offered_to` field on the ability** for The Barrier's group. It has one consumer, which falls under `standards-engine.md`'s threshold, and a card-local eligibility already expresses it.

**Collapse the lead into a plain named investigator on the wire.** Equally cheap, but the host could no longer show that the lead is deciding, which is the one thing that tells a player why a prompt arrived at their seat.

*Folded: #1185, #1451, #1244, #1700, #1706, #1709, #1711, #1141, #1786, #670, #1648, #1652, #1654.*
