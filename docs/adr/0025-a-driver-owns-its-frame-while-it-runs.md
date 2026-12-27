# A driver owns its frame while it runs

An investigator holding Cover Up 01007 is defeated. Cover Up prints *"Forced - When the game ends, if there are any clues on Cover Up: You suffer 1 mental trauma."*, so the elimination can't run its steps at once: it pushes an `Elimination` frame, whose first step emits the weakness-scoped game-end point and whose second runs steps 1–6 once Cover Up's trauma has resolved. The emit only queues ([ADR 0003](0003-emitting-a-timing-point-queues-abilities.md)), so the frame must sit *beneath* the abilities it queued. On the stack-side convention the driver gets that right by hand: it finds its frame on top with `top_mut`, moves the cursor to the second step, and only then emits. Swap those two lines and the trauma lands after steps 1–6.

`drive_frames` had already matched on the `Elimination` frame before calling that driver. The driver fetched it again through a panicking accessor, and its signature, `fn(&mut Cx) -> EngineOutcome`, didn't say which frame it drove. A test of it had to stage a stack.

**So an owned driver is handed its frame by value and says what becomes of it.** `step_owned` (`crates/game-core/src/engine/dispatch/step.rs`) pops the top frame, which must be the driver's kind, marks the stack, calls the driver, and applies the `Step` it returns:

- **`Keep(frame)`** — the frame continues. It goes back at the mark's slot, *beneath* everything the driver pushed during its call, the move `drive_native_tail` already made ([ADR 0020](0020-a-native-resolves-in-program-order.md)). The slot is lifted by one if an ending was latched at the bottom meanwhile ([ADR 0004](0004-a-latched-resolution-cancels-opportunities-not-resolutions.md)). The elimination's driver returns `Keep` with its cursor at the second step, and the order of the cursor write and the emit no longer matters.
- **`Suspend(frame)`** — the frame is the prompt. It goes back on top, and the step function suspends on it, so the prompt table still reads the prompt off the top of the stack. Nothing may have been pushed during the call, which a debug assertion checks.
- **`Done(outcome)`** — the frame is spent, and the outcome is the step's.
- **`Reject(frame, reason)`** — the driver turns the step or the answer down. The frame goes back on top as it was found, and the step function returns `Rejected`. Validate-first holds without the apply's snapshot rollback, which stays only as the backstop, so a driver rejects before it changes anything: a change made before `Reject` survives the put-back, and only the rollback would undo it. A reject that can only come after a change returns `Done(Rejected)` instead, spending the frame, and leaves the rollback to restore it. A player's Mythos encounter draw is the case: an answer other than `Confirm` is a `Reject`, but an unknown card code and a card type no encounter deck holds are only found once the card has left the deck, so those two return `Done(Rejected)`.

`Step` is crate-internal and never reaches the wire. The `EngineOutcome` a client sees is unchanged.

**The answer to an owned prompt frame goes through the same step function.** `resolve_input` is entered with the prompt frame on top, which is `step_owned`'s precondition, so a frame kind has one mutation path rather than a stack-side one for answers and an owned one for driving. The deal of damage shows it: its resume credits the player's assignment onto the frame it is handed, moves the cursor to `Announce` and `Keep`s it. The attack loop's order pick (`resume_attack_order_pick`) and an effect node's pick (`resume_effect_choice`) are owned the same way: a bad pick is a `Reject`, and an effect's pick is written onto the frame it is handed, which it `Keep`s.

## Which drivers are owned

**Owned drivers keep a one-line adapter with the stack-side signature**, `fn(&mut Cx) -> EngineOutcome { step_owned(cx, <adapter>_owned) }`, whose body is the adapter's name with `_owned` appended (`drive_elimination` → `drive_elimination_owned`, `resume` → `resume_owned`), so every `drive_frames` arm and every `resolve_input` arm calls a driver the same way whichever convention it is on.

Eighteen drivers take their frame owned:

- the seven that pop their frame on entry, which mostly return `Done`: `step_effect_frame`, `close_effect_base`, `dispose_play_from_hand`, `resume_move_enter`, `drive_parked_attack_loop` (with its order pick's resume), `drive_native_tail` and `resume_action_resolution`. `step_effect_frame` keeps a `Seq` or `ForEach` beneath the child it pushes, and suspends a designated **Fight** or **Evade** on its target pick; an effect node's pick goes through it too;
- elimination, the deal of damage and the hand-discard cost (`drive_elimination`, `drive_deal_damage`, `hand_discard_cost::drive`), with their resumes;
- the weaknesses drawn together and waiting to resolve (`cards::waiting_weaknesses::drive`), with its resume, which keeps its frame beneath the weakness it starts;
- the delayed effects and waiting tests that have come due (`skill_test::delayed_effects::drive`), with its resume, which keeps its frame beneath each effect it starts, the last one included;
- clue allocation, the act/agenda advance and the Mythos encounter-draw loop (`clue_allocation::drive`, `advance_reverse::drive`, `drive_encounter_draw`), with their resumes;
- a drawn encounter card (`drive_encounter_card`), which keeps its frame beneath what disposing of the card pushed, and then spends it on the card's surge, the next card's frame taking its place;
- the scenario's setup (`scenario_setup::drive`), which keeps its frame beneath whatever setup pushed and begins round 1 from it;
- the scenario's ending (`scenario_end::drive`), which keeps its frame beneath the game-end abilities and then beneath whatever the resolution pushed. It is the one frame `insert_beneath` takes back only at the bottom of the stack ([ADR 0004](0004-a-latched-resolution-cancels-opportunities-not-resolutions.md)).

`drive_native_tail` takes its frame owned but keeps its own re-park and returns `Done`. Its remainder goes beneath the first frame it pushed that starts a deferral, which can be *above* a caller-owned emit it pushed earlier in the same call; the generic `Keep` slot would put it beneath that emit and change the order.

**A spawn choice is only ever a prompt**, so it has no driver, and its resume (`resume_spawn_choice`) takes it owned.

**An effect `Leaf` resting at a prompt keeps its self re-push**, and `step_effect_frame` returns `Done` with whatever `step_leaf` reached. The frame is rebuilt and suspended by `suspend_leaf_in_place`, deep inside the leaf's evaluation, and one of its five callers is `NativeCx::suspend`, which a native in `cards` returns from directly. Making it a `Suspend` would thread `Step` through every one of those paths and the native API for no change in order: nothing is pushed before the re-push.

**The rest stay on the stack-side convention, each for a named reason:**

- **Both coordinators**, `dispatch_emit_event` and `dispatch_timing_point`. A resolve step pops the coordinator itself (`void_remaining_sequence`, which the skill test calls), and `park_in_effect_base` moves it. They would also need a `Keep` that carries a child's prompt.
- **The open turn.** The fast-window auto-skip runs inline in `run_fast_continuation` and branches on `top_of::<InvestigatorTurnFrame>()`, so with the turn frame popped it would silently take the phase-anchor branch. `active_investigator`, `turn_open` (true when the frame is missing) and `turn_frame_mut` read the turn frame too.
- **The reaction windows.** About eight helpers, shared with `resolve_input`, assume the window is on top, and a window is two frame kinds.
- **The phase anchors.** Other frames' drivers write them through `topmost_of_mut`, and `run_fast_continuation` calls into them.
- **`skill_test::advance`**, which searches down the stack rather than reading the top.

A new frame kind is written owned unless it shares one of those blockers.

**The two conventions are a transitional state, and it ends when the last driver in that list takes its frame owned.** Then three parts go together: this list and its paragraph; the paragraph of `docs/agents/standards-engine.md` (*Emit a timing point in tail position*) that opens *"Arming before emitting binds only an old-convention driver"*; and the paragraph of [ADR 0003](0003-emitting-a-timing-point-queues-abilities.md) that opens *"Emitting in tail position after advancing the cursor binds only old-convention drivers"*, which each keep only what they say of an owned driver.

## Why `Keep(frame, outcome)` waits

A driver that pushes a child prompt and keeps its frame beneath it would need a `Keep` that also returns the child's `AwaitingInput`. Every driver that needs that is in the blocked set above, chiefly the coordinators, so the variant would have no caller. It is the known next variant, added with the first owned driver that needs it.

*Folded: #1699, #1704, #1130, #670, #1804, #1652, #1654.*
