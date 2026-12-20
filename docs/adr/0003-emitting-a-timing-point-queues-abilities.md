# Emitting a timing point queues its abilities; it does not resolve them

`queue_event` is the single dispatch chokepoint for the forced and reaction abilities at a framework timing point, and *firing* an ability means *pushing a frame*: `initiate` pushes the ability's effect frame and returns that effect, `push_reaction_window` pushes a `TimingPointWindow`, and 2+ simultaneous forced hits push a lead-ordered run. Nothing is evaluated synchronously, so when an emit returns its abilities are **queued**, not **resolved**, and `queue_event` returns nothing for a caller to mistake for a result. The decision recorded here is the contract that follows: a caller with work to do after the emit must put that work on a resumption frame and emit in tail position.

This needs recording because `queue_event` once returned an `EngineOutcome`, and four call sites read its `Done` as "nothing happened" and ran their tails synchronously, pushing them *above* the abilities they had just queued. The worst of them, `enemy_phase_end`, pushed the Upkeep phase anchor over agenda 01107's *"Forced – At the end of the enemy phase: Each unengaged [[Ghoul]] enemy moves 1 location towards the Parlor"* — and because phase anchors pop-and-push rather than drain, that frame was orphaned at the bottom of the stack for the remainder of the scenario. The Gathering's agenda-3 Ghoul movement never happened in real play, and the round-end doom counted pre-move positions. Every one of those sites carried a comment asserting a loud guard against exactly this; no such guard has existed under the frame model, and the comments were what persuaded each successive author that the site was safe.

## Considered options

**Restoring synchronous resolution for the 0/1-hit cases** — evaluate the effect inline and only push a frame when it suspends — was rejected because it reintroduces two resolution models with different ordering semantics, and the frame model is what makes suspension across an `apply()` boundary work at all. The bug is not that abilities are frames; it is that four sites believed they weren't.

**A required tail parameter** (`queue_event(cx, event, Tail::None | Tail::ResumesOnFrame)`) would make the question unskippable at every call site, and was rejected on proportionality: twelve of the seventeen emit sites already pre-advance a cursor, park beneath the window, or emit in tail position, and would pay a permanent readability cost for the four that didn't.

**Comment-only** was rejected on the evidence: the comments *were* the failed mechanism.

## Consequences

The names are `queue_event` and `queue_forced_triggers`, never `emit_event` and `fire_forced_triggers`. "Fire" is the more subtle liar of the two — it reads as "resolve now" and appeared in the doc-comments the broken sites were written against — so naming only one of them this way would leave the trap in place. `queue_forced_triggers` does return an `EngineOutcome`, because its ability can fail to resolve at its address and be `Rejected`; its `Done` means queued.

A debug assertion on `ContinuationStack::push` backstops the class: pushing a phase anchor while any queued ability frame is on the stack panics. It names the offending frame, costs nothing in release, and fires at the push that makes the mistake — reporting the caller's location — rather than several phases later when the symptom appears.

A site that pre-advances its cursor is correct by construction, and needs no check after its emit. `damage_enemy`'s `EnemyDefeated` emit is the case: `apply_follow_up_step` pre-advances the `SkillTest` cursor before the follow-up pushes anything, and `advance` yields whenever the `SkillTest` is no longer the top frame, so the whole defeat, the enemy's leaving play included, resolves before the test resumes.

**Emitting in tail position after advancing the cursor binds only old-convention drivers**, the ones that find their frame on top of the stack and change it there. A driver that owns its frame ([ADR 0025](0025-a-driver-owns-its-frame-while-it-runs.md)) returns `Step::Keep(frame)`, and the step function puts the frame back beneath the emit's frames whenever its cursor moved. The resumption frame is still required; it is the order on the stack that is no longer the driver's to get right. This paragraph is transitional: once the last driver ADR 0025 lists as blocked takes its frame owned, its first sentence goes and the rest stays.

*Folded: #928, #962, #1486, #1545, #1710.*
