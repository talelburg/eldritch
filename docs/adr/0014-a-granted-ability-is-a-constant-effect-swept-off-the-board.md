# A granted ability is a constant effect swept off the board

`CardRegistry::abilities_for` is `fn(&CardCode) -> Option<&'static [Ability]>`. It takes a card code and nothing else, and #774 refined that to *"static per side"* — a location shows its back's abilities while unrevealed and its front's while revealed, one choice made in one place by `engine::abilities_in_effect`. Either way, what a card can do is a pure function of the card.

The Gathering's Lita Chantler pair prints abilities that no card has. Parlor 01115, verbatim (`data/arkhamdb-snapshot/pack/core/core_encounter.json`):

> While Lita Chantler is not controlled by a player, she gains: "\[action\]: **Parley.** Test \[intellect\] (4). If you succeed, take control of Lita Chantler."

Lita Chantler 01117:

> While you control Lita Chantler, she gains:
> "Each investigator at your location gets +1 \[combat\].
> \[reaction\] When an investigator at your location successfully attacks a \[\[Monster\]\] enemy: That investigator deals +1 damage."

`glossary/Gains.md` says what that means: *"If a card gains a characteristic (such as an icon, a trait, a keyword, or ability text), the card functions as if it possesses the gained characteristic."* Lita **has** the Parley — she is the source an activation names, and it is her ability that resolves. But it is not printed on her, it is printed on the Parlor; and which of her two ability sets she has depends on whether anybody controls her, which is game state.

**So a grant is a constant ability's effect, found by a board sweep, and merged into the recipient's abilities one layer above the registry.**

```rust
// card-dsl
ConstantAbility {
    condition: Option<Condition>, // evaluated by the sweep, not by the evaluator
    effect: Effect::Grant {
        to: GrantTarget,          // SelfCard | Card(code)
        abilities: Vec<Ability>,
    },
}
```

`abilities_in_effect::for_source` — the funnel #774 already built, through which **every** reader asks what abilities a card has — returns the side-in-effect printed abilities plus whatever the sweep grants. The sweep reads the same board walk `modified_value::sweep` does ([ADR 0018](0018-one-trigger-scan-walks-the-whole-board.md)), less an eliminated investigator's cards, matching `Effect::Grant` where that one matches `Effect::Modify`; and that sweep reads the funnel too, so a granted bare `Effect::Modify` reaches stats exactly as a printed one does. A card's grants are printed on other cards, so answering one card means looking at the whole board. The funnel does that look once per read: it builds an ability view from one walk, keeping every grant and every blank, and answers each card from it. A reader that asks about many cards — the modifier sweep, the constant sweep over what an investigator controls, the timing coordinator's per-cell trigger scans, and the turn and Fast-window menus' listing loops — builds one view and asks it per card, so the read is linear in the board rather than quadratic. The view borrows the state, so it cannot outlive a mutation, and nothing it keeps is stored on `GameState` ([ADR 0005](0005-a-modified-quantity-is-recalculated-at-every-read.md)). The funnel takes its registry by argument, as a modified value does, because both are pure queries over `(state, registry)`.

**The condition is on the constant, not on each effect and not an `Effect::If` around one.** Any constant carries one, whatever it does: a grant, a modifier, a movement block, *"cannot leave play"*. A constant ability's effect is *inspected* by a sweep, never *executed* by the evaluator, so it cannot borrow the evaluator's control flow: there is no resolution in progress, none of `EvalContext`'s `skill_test` / `discovery` / `choice` bindings exist, and the "else" of *"this ability applies"* is silence. So the constant carries the condition as data, as `ConstantAbility::condition`, and every reader asks it through one function, `abilities_in_effect::condition_holds`. The alternative is teaching each sweep to see through `Effect::If`, and two sweeps with different traversal power would give two answers to *"does this constant apply"*. A field on each effect that wants one has the same fault more slowly: a reader honours the condition only where somebody remembered to declare it.

**The condition is checked last, after the effect and the audience match.** A condition may read a modified value, and the check would loop if a read asked it of constants that contribute nothing to that read. Four shapes would loop all the same, and no card has any of them:

- a modifier whose condition reads the quantity it modifies;
- two modifiers whose conditions read each other's quantity;
- a grant whose condition reads any modified value, since every modifier read asks what each card has been granted before it can match anything;
- a text-box blank whose condition reads any modified value, since building the ability view asks which investigator cards are blanked.

The first card to print one needs a depth guard or a fixed point, and a rule for what the answer is.

**"This card" in a condition is the card that has the constant.** For a grant's own condition that is the granter, which the grant is printed on. For a condition on a constant *inside* a grant it is the recipient: by `Gains.md`, *"the card functions as if it possesses the gained characteristic"*, and the recipient is the ability source for anything it gains (`GLOSSARY.md`, **Granted ability**).

**`Condition::SkillTestKind` on a constant is answered from the read's context, not from the test in flight.** The ability view is built for one `ReadContext`, so a grant's *"while investigating"* and a modifier's (Magnifying Glass 01030) get the same answer. The investigator dock and the prey ranking read *outside a test* even during one. Executed effects ask `eval_condition`, which reads the live game.

**The sweep reads printed abilities only.** It reads the view's private `printed_in_effect` — the side choice and the blank, without grants — rather than the merged public `for_source`. Two things follow. A grant cannot itself be granted, so there is no fixed point to iterate to and no termination argument to make; and the address below indexes a vector that is a pure function of `(code, side, blanked)`, which is what makes it sound. A text-box blank (Stubborn Detective 01103) is the one input that is board state: it empties an investigator card's printed vector rather than reindexing it, so an address names either the ability it was minted for or nothing, and a blanked granter's grants vanish and lapse like any other. A granted grant does not misfire — it does not apply, as a limitation with a `TODO` naming its promotion.

**An ability is addressed by where it is printed.** `ResolutionCandidate.ability_index: u8` becomes:

```rust
enum AbilityAddress {
    Printed(u8),
    Granted { granter: CardCode, ability: u8, sub: u8 },
}
```

An ability has no id; a candidate minted by a scan is re-resolved by address when it fires, across a suspension. With a state-dependent ability list, a position in the merged vector is not an identity — and Lita is the card that proves it, because taking control removes the Parley and adds two buffs in the same instant, inside the Parley's own resolution. Before this, the merged index 1 on 01117 would mean *"\[action\] Parley"* at scan time and *"`Modify(Combat,+1)`"* at resolve time. `granter` is a `CardCode` rather than an `AbilitySource` because a grant is declared by printed text, and the Parlor's clause means the same thing whichever `LocationId` it landed on. Resolution re-derives the grant, so a granter that left play or whose condition flipped resolves to `None` and the candidate lapses through machinery that already exists (`lapse_reason`).

**Who "you" is for a source with no controller, answered here.** The sweep evaluates a grant's condition with `Option<InvestigatorId>` — the recipient's controller, `None` when uncontrolled — and a condition needing a "you" against `None` does not hold. All three near cards land: 01115's *"not controlled by a player"* is board-global, 01117's *"while **you** control"* is self-reducing on a self-grant, and Higher Education 02187's *"while **you** have 5 or more cards in your hand"* is supplied by a controller a player asset always has. The rule is [ADR 0019](0019-every-prompt-names-who-answers-it.md)'s, which extends it to every constant: "you" is the controller of the recipient, and an investigator controls themselves.

**That answer forces one `Condition` variant, and it meets `standards-engine.md`'s threshold on the same pair this ADR is about.** 01115's gate has to be answerable with **no** "you" bound, and the card-local escape hatch cannot be: a `Condition::Native` predicate is `fn(&GameState, &CardRegistry, &EvalContext) -> bool`, and an `EvalContext` names a controller, so a native cannot be asked anything at all on behalf of an uncontrolled card. (Widening that signature to `Option<&EvalContext>` is cheap, but it widens an escape hatch: `native_condition_for` is the registry's one native predicate lookup in `card_registry.rs`, and its `TODO(#609)` is to promote the compound, target-referencing predicates to declarative vocabulary.)

So `Condition::ControlStatus { code, status }`, board-global by construction. **The polarity is a named field rather than a wrapping `Condition::Not`**, because the two consumers are complements on the same pair: 01115 asks for `ByNoPlayer`, and 01117's *"While **you control** Lita Chantler"* asks for `ByAPlayer` — self-reducing on a self-grant, since the sweep binds "you" to the recipient's own controller. A negation combinator would have had one consumer and would have had to propagate the *"cannot be asked"* case rather than invert it; a two-valued status has two consumers and cannot get that wrong.

## Considered options

**A card-local native, promoted at the third consumer.** On #368's precedent: a `native_grants_for(tag) -> fn(&GameState, &EvalContext) -> Vec<Ability>` registry lookup, with a `TODO` promoting it to a declarative variant later. Rejected on `standards-engine.md`'s stated threshold — *"A new `Effect` (or `EventPattern`) variant waits until **two or more hand-written cards want the same pattern**"* — which 01115 and 01117 meet on day one, inside this cluster, before any promotion trigger could fire. The snapshot puts more behind them: 102 cards read `gains:`, and the near backlog holds "Jazz" Mulligan 02060 (*"While 'Jazz' Mulligan is not controlled by a player, he gains: '\[action\]: **Parley.**…'"* — identical in shape to 01115), All In 02068, Fold 02069, Clover Club Lounge/Bar/Cardroom 02071-73, and Museum Halls 02127, whose unrevealed back grants an ability to a *different location*. The native also has no natural keying: the grant would be registered under the recipient's code while being printed on the granter's card. And it inherits the `EvalContext` problem above — it could not be asked about an uncontrolled recipient at all.

**Widen `abilities_for` to take `&GameState`.** It makes every card's ability lookup a state-dependent call at all of its call sites, including the card-local `abilities()` round-trips inside `crates/cards` that are answering *"what does this card print"* and have no state to pass. It also inverts what the registry is for: `card_registry` is the bridge that lets `game-core` reach `cards` without depending on it, and its lookups take a card code and nothing else, by design. A registry that reads game state is a second evaluator.

**Put both ability sets on Lita's own card, gated by eligibility predicates.** Cheapest by a wide margin: two natives on 01117 asking *"is the Parlor in play and is Lita uncontrolled"* and *"is Lita controlled"*, no sweep, no address change. Rejected because it attributes the Parley to the wrong card and leaves 01115's printed clause unimplemented, and because `Gains.md` makes granted-vs-printed a distinction the engine would then be unable to draw — *"'Gained' characteristics are not considered to be 'printed' on the card."* It works only while Lita cannot be in play without the Parlor, which is a fact about The Gathering rather than about either card.

**Keep `ability_index: u8` and re-check the trigger shape at resolve.** The cheap version of the addressing fix: the forced and reaction resolvers assert the ability at the index still has the trigger kind the candidate was minted for, as `resolve_activated_ability` already did. It catches every swap except one ability replacing another of the same trigger kind. Rejected because `ResolutionCandidate` rides `GameState` across the wire (`protocol::ServerMessage::Hello` carries `state: Box<GameState>`), so its addressing is in the serialized shape — and this is the one moment when the whole mechanism is already open.

## Consequences

**`None` from `for_source` means *"no printed **and** no granted abilities"***, not *"this card implements nothing"*. The callers that reject on it want that same rejection.

**Ownership becomes a property of an in-play card.** `CardInPlay` carries an `owner: Owner` — an investigator, the encounter deck, or the scenario (`GLOSSARY.md`, **Owner / Controller**) — which every caller of `CardInPlay::enter_play` states, and which the leave-play exits in `game_core::engine::board` read. Taking control moves the instance without changing the owner, which is the whole content of Lita's ruling (<https://arkhamdb.com/card/01117>): *"You take control of Lita only **temporarily**, until the end of the scenario. Taking control of her doesn't make her a part of your deck."* Her removal then derives rather than being special-cased — *"If Lita leaves play while a player controls her temporarily during 'The Gathering' scenario **(i.e. while she is technically not a part of that player's deck)**, remove her from the game (do not place her into any discard pile)."* The parenthetical is the derivation; encoding only the conclusion would throw away the premise. This is reachable two ways once she is controlled — soak defeat and slot make-room if the controller later plays another Ally.

**Entering a play area is now two things.** `slots::enter_asset_making_room` takes a `CardInPlay` rather than a `CardCode` — the take-control path must preserve `instance_id`, `ability_usage`, `accumulated_damage`/`horror` and `uses`, and the frame's job (holding the card that is in no zone, ADR 0002) is served strictly better by the instance. It also takes an `AssetEntry`, because only one of the two paths is a card *entering play*: a card whose control changed was already in play, and announcing it would fire every after-enters-play reaction a second time.

**A granted ability cannot carry a printed usage limit.** `CardInPlay::ability_usage` is a `BTreeMap<u8, _>` keyed by printed index — a JSON object key is a string, so an enum key does not survive the wire — and a granted ability has no printed index. `reject_untrackable_usage_limit` refuses one before any cost is paid, beside the same refusal for a source with no card instance (#699). No corpus grant prints a limit; the Parlor's Parley is unlimited.

**`Effect::If { then: Grant }` is a trap.** It is silently invisible to the sweep, as any constant's effect wrapped in an `If` is to its reader. `ConstantAbility::condition`'s doc-comment says so, and the granting cards' card tests catch it, because a skipped grant leaves its ability out of the game: `lita_parley.rs` fails when the Parlor's grant is wrapped, and `lita_chantler.rs` when Lita's own is (`crates/cards/tests/integration/`).

**The two grants are complements, and nothing enforces it.** 01115 grants while Lita is uncontrolled, 01117 while she is controlled, so exactly one fires. That is a property of the two cards agreeing, not of the mechanism: a third card granting to Lita would simply append. This is correct — `Gains.md` puts no cap on gained characteristics — but the engine has no notion of a grant *replacing* one, which is the shape to watch for.

---

*Folded: #773, #977, #1038, #1127, #1186, #1501, #1536, #1595, #1647, #1785, #1786.*
