# A native resolves in program order

They're Getting Out! 01107's reverse prints *"Each investigator that has not resigned is defeated and suffers 1 physical trauma."* Its native makes two kinds of call: one that defeats them all, then one for each that gives the trauma. The defeat can stop partway for a prompt: a *"when the game ends"* ability such as Cover Up 01007's is a frame the engine resolves only after the native has returned. The trauma is a plain write to the campaign record. Run as called, it would land before the defeat it follows has finished. Two calls that each push a frame go wrong the other way: the stack is last in, first out, so a native that deals harm twice would have the second deal resolve first.

A native is ordinary Rust, read top to bottom, but its exits ran on two clocks. A direct write (placing doom, revealing a location) landed when called. A push (`deal_harm`, `move_investigator`, `resolve_encounter_card`, an engagement tie left for the lead) left its work for after the native returned. So "take harm, then X" wrote X before the harm was assigned. #1189 refused a direct write made while a pushed prompt was pending. That caught the bug, but it left every author tracking both clocks and every new exit waiting for someone to decide which clock it ran on.

**So a native resolves in the order its author wrote it.** Its exits run at once until one leaves work pending. From then on, every exit it calls is held as an op on a `NativeTail` frame directly beneath the frame that started the deferral, and the drive loop runs the ops in call order once that frame has resolved. An op that leaves work pending again re-parks the rest of the tail beneath that work. So They're Getting Out 01107's native defeats the investigators and then has each suffer the trauma, in the order the card prints.

A tail holds a call as a `NativeOp`, so a new exit that returns `()` or an outcome needs a `NativeOp` variant and an arm in `NativeOp::run`.

## What starts the deferral

**Every frame the native's exits push starts it, except the coordinator (`EmitEvent`) frame of a caller-owned condition** ([ADR 0008](0008-a-triggering-condition-resolves-inside-its-own-sequence.md)'s `ConditionResolution::Caller`). It doesn't matter whether the frame is a prompt yet: a deal, a lethal `deal_damage_to_enemy`'s defeat, a move's arrival, an encounter card's frames, an engagement tie and an `Elimination` all start it. An engagement tie is pushed wherever an enemy comes to stand ready and unengaged beside several investigators its prey can't tell apart: a spawn, `relocate_enemy`, a move that strands an enemy at its origin, an elimination's step 3, and `engage_ready_enemies`.

A caller-owned condition's frame holds only its `when`/`at`/`after` cells, because the caller has already made the change. A spawn is the case: the enemy is on the board before `EnemyEnteredPlay` is queued, and whatever the native does next must not sink beneath that window. `glossary/Effects.md`: *"All aspects of an effect have timing priority over all "after..." triggering conditions that might arise as a consequence of that effect."*

A coordinator-owned condition's frame does start it, because its resolve step is effect work still to be done. Guard Dog 01021's 1 damage, when it kills, only announces `EnemyDefeated`, and the enemy leaves play at that frame's resolve step. An exit called after it waits for that, and still runs before Roland Banks 01001's *"After you defeat an enemy"* reaction is offered, which waits for the native's whole effect. So the rule needs no revisiting as ADR 0008's migration goes on.

**The pushed frames are the ones above the stack's length when the native was entered**, lifted by one if an exit latched the scenario's ending. `end_scenario` inserts the ending frame at the bottom of the stack ([ADR 0004](0004-a-latched-resolution-cancels-opportunities-not-resolutions.md)). Without the offset, the native's own parent frame would count as pushed. The tail driver marks the stack the same way before each run of ops.

**The tail sits above any caller-owned frames queued before the deferral.** Once a native that spawned an enemy and then dealt harm defers, the stack from the top is: the deal, then the tail holding the rest of its calls, then the enemy's `EnemyEnteredPlay` frame. Windows queued before the deferral keep the order they had. None of them opens yet: the `at` and `after` cells of every condition the effect raises, a deal's included, wait on the effect's base beneath the tail until the whole effect has resolved ([ADR 0021](0021-an-effect-resolves-in-full-before-its-consequences.md)). That is the second place `Effects.md`'s rule applies.

## Reads after the deferral are refused

After the deferral, the board the native can see is not the board the pending frames will leave. **A `state()` read after the deferral makes the native `Rejected`**, and the apply's snapshot rollback undoes everything. So does an exit that returns a value (`take_encounter_top`, `discard_from_play`, `spend_uses`, `move_horror`, and the rest): a placeholder would lie to the caller, and a continuation closure can't ride a frame that serializes. `cards()` stays allowed, because the registry doesn't change during an apply.

**A deferred exit returns `Done`, meaning queued**, in the sense [ADR 0003](0003-emitting-a-timing-point-queues-abilities.md) gives the word. Op preconditions are not checked up front. An op that turns out `Rejected` when the tail runs it rejects the whole apply, which rolls back cleanly. Choose-before-write is unchanged: a suspend after the deferral is a suspend after a write.

The tail frame is Driven and completes under a latched ending, because it is mandatory resolution already under way. It also counts as a queued ability for the phase-anchor assertion. It holds its source, its ops and a cursor, and serializes like every other frame.

**A scenario's setup and its resolution resolve the same way.** Each is one function in the campaign guide's order, over a context with the same exits, so its tail is the same frame, whose source is the setup or the resolution rather than a native's tag. The exits only a setup, or only a resolution, may call are `NativeOp`s too.

## What it changes in the corpus

**They're Getting Out 01107**'s act-3 bullet, *"Each investigator that has not resigned is defeated and suffers 1 physical trauma."*, resolves in printed order: one exit defeats everyone together, then one per investigator gives the trauma. If Roland holds Cover Up 01007, the eliminations wait on an `Elimination` frame for its game-end Forced, so every physical trauma lands after all of them, steps 1–6 included, and so after Cover Up's mental trauma.

**The Barrier 01109** reads its own writes and is unchanged. Its reverse is *"Reveal the Parlor. Put the set-aside Lita Chantler into play in the Parlor. Spawn the set-aside Ghoul Priest in the Hallway."* The reveal pushes nothing. Putting Lita, an asset, into play at a location logs `CardPutIntoPlayAtLocation` and pushes no frame at all. Only the Ghoul Priest's spawn can push one, an engagement tie, and it is the last call.

**The Necronomicon 01009 is two natives**, `seq[move, discard-if-empty]`, for *"Move 1 horror from The Necronomicon to Daisy Walker. Then, if The Necronomicon has no horror on it, discard it."* A move that defeats Daisy can leave work pending: an enemy engaged with her, tied between two investigators beside her, pushes an engagement tie for the lead. In one native, the read after that move would reject the action. As the second native, the discard reads the board once the tie is answered. A game-end weakness's `Elimination` frame is held back the same way.

## Considered options

**(B) Natives return a plan instead of calling exits.** It is purer, but it forbids every read of the native's own writes (The Barrier reveals the Parlor and then puts Lita into play in it), and it rewrites every native.

**(C) Keep #1189's refusal.** It catches the bug, but it leaves two clocks. The next card that prints "take harm, then X" would have to be written in reverse order or split into two natives.

*Folded: #1205, #151, #1309, #1486, #1699, #1704, #1705, #1708, #1709, #1710.*
