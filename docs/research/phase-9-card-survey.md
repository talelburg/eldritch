# Phase 9 card survey: what each remaining Night of the Zealot card needs

Survey for #1631 (map: #1629), read against `main` at 31ed761c on 2026-12-19. It states facts. Where a gap could be closed in more than one way it names the ways and picks none.

## Summary

**85 Core entries have no implementation**, not counting the placeholder 01000: the 22 XP cards, and 63 scenario and encounter entries.

- **9 need no module at all**: the cards with no ability beyond keywords, prey and spawn lines (01111, 01112, 01116, 01118, 01119, 01125, 01159, 01160, 01161).
- **13 can be written today** with the current DSL and native exits: 01043, 01054, 01057, 01069, 01084, 01094, 01095, 01122, 01133, 01149, 01150, 01173, 01176. Each can still meet one of the general gaps its section names.
- **63 are missing at least one capability.** The [table](#missing-capabilities) lists them.

**For #1641 (vocabulary).** The gaps with the most consumers are doom on an enemy (6 cards), usage limits on a location (8), moving clues between holders (6), adding an enemy to the victory display (4), the nearest enemy (3), searching the encounter deck and drawing (3), revealing another token (3) and investigating with another skill (3). The Gathering on Hard or The Midnight Masks is the first to need each of them, except investigating with another skill, which waits for The Devourer Below.

**For #1640 (decks and zones).** Five cards need something no zone or cursor covers: the Cultist deck (01123), an agenda whose reverse is an enemy (01121), a card that is both act and agenda (01145), and cards from the collection (01144, 01146). Act 01148 also needs clues on the act.

**For #1642 (rules gaps).** 29 open issues pass the map's test, 5 of them only in part ([list](#open-issues-against-the-maps-test)). **Gaps with no open issue** that a player would see:

- A card that moves you into Graveyard during a skill test makes the engine reject the whole action.
- Defeat reads printed health and sanity, so The Masked Hunter, Umôrdhoth and Dreams of R'lyeh would have the wrong totals.
- Doom is cleared after an agenda's reverse, so 01143's reverse loses the doom it places.
- Dodge can't come before "Wolf-Man" Drew's Forced ability, as his ruling requires.
- Nothing enforces uniqueness.

Of the pipeline fixes, #575, #578, #765, #1131 and part of #579 change a card here. **#574 does not: no Core enemy prints a dash.** #1133 (Amnesia with two weaknesses in hand) can't happen with Core cards. #1031 is needed by one card, Herman Collins 01138.

[Eight rules questions](#rules-questions-for-the-maintainer) need the maintainer.

## How to read this

- **Card text and rulings are verbatim** from `data/arkhamdb-snapshot/pack/core/` and `data/arkhamdb-faq/core/`. A card with no *Rulings* block has no file there, so it has none. Enemy and location numbers are left out.
- **Paths.** `dsl.rs` and `card_data.rs` are in `crates/card-dsl/src/`; `clauses.rs` and `raw.rs` in `crates/card-data-pipeline/src/`; `card_registry.rs`, `state/…` and `engine/…` in `crates/game-core/src/`. Bare engine file names are under `engine/` (`native_cx.rs`, `evaluator.rs`, `modified_value.rs`, `board/leave_play.rs`) or `engine/dispatch/` (the rest; `take.rs`, `fight.rs` and `move.rs` are in its `actions/`, `harm.rs` in `combat/`, `reveal.rs` in `skill_test/`). `enemy.rs`, `game_state.rs` and `continuation.rs` are in `state/`.
- **"Writable"** means with today's DSL, plus a card-local native where an exit exists.

**Which cards need a module.** `is_playable` is "has a record in `cards::impls::ALL`" (`card_registry.rs:535`). Its only production caller checks the investigators and their decks at scenario start (`phases.rs:36`). So:

- A **player** card needs a record even with no ability: 01094 and 01095.
- An **encounter** card with only keywords doesn't. `is_playable` answers "no" for it, and nobody asks. The Gathering already uses eight such cards.

Tests use Shotgun 01029 and Hot Streak 01057 *because* they are unimplemented (`codes::UNIMPLEMENTED_SHOTGUN`, `codes::UNIMPLEMENTED_HOT_STREAK`, read in `crates/cards/tests/integration/roster_seating.rs`), so implementing them means picking other cards there.

## Missing capabilities

"Threshold" is the rule in `docs/agents/standards.md`: a new `Effect` or `EventPattern` variant waits for two hand-written cards. The same file exempts a constant the engine *reads*, which gets a variant at its first consumer; those rows say *constant*. A row with no DSL variant in question says *engine*. **G** is The Gathering, **MM** The Midnight Masks, **DB** The Devourer Below, **XP** a card bought after the first scenario.

### Tokens, counts and targets

| Capability | Cards | First | Open issue | Threshold |
|---|---|---|---|---|
| Doom on an enemy: hold it, count it, clear it | 01120, 01142, 01143, 01169, 01170, 01171 | MM | #792 | met |
| Count enemies by trait, or the doom on them, read live | 01104 (built, frozen at reveal), 01120, 01142 | G | #1138 (its text covers enemies at a location, not in play, and not doom) | met |
| The nearest enemy, by trait or any | 01120, 01142, 01171 | MM | none | met |
| Clues moved outside a discovery: investigator to location (01120, 01136), pool to investigator (01134), pool to location (01156), pool to act (01148), investigator to pool (01135) | 6 cards | MM | none | met as a family; only investigator to location has two on its own |
| Clue cost | 01139, 01148; as a group, 01123 | MM | none | met; the group form has one |
| Cost: discard 4 cards from hand, on an [action] | 01138 | MM | #1031 (the timing, not the count) | one |
| Cost: harm to the source card | 01028, 01082 | XP | none | met |
| Add uses to a card in play | 01026, 01070 | XP | none | met |
| Heal an enemy | 01137, 01179 | MM | none | met |
| Ready an enemy | 01157 | DB | none | one |
| Return a card in play to hand | 01040 | XP | none | one |

### Cards changing zone

| Capability | Cards | First | Open issue | Threshold |
|---|---|---|---|---|
| Add an enemy to the victory display without defeating it | 01138, 01139, 01140, 01141 | MM | none | met |
| Search the encounter deck and discard pile for an enemy, draw it, shuffle | 01104, 01142 (both Hard / Expert), 01171 | G (Hard) | none; #1060 covers surge and peril on the draw | met |
| Discard from the encounter deck until an enemy, spawn it at a location | 01143, 01147 | DB | none | met |
| Spawn at a named location an enemy that isn't set aside | 01143, 01146, 01147, and the setup Acolytes | MM (setup) | none | met |
| Spawn lines: any empty location (01169, 01170), engaged with prey (01121b), one of two cards of that name (01137), a name with a period (01141) | 5 cards | MM | #670, #578, #575 | constant |
| Shuffle an enemy in play into the encounter deck | 01083 | XP | none | one |
| An extra deck (the Cultist deck) | 01123 | MM | none (design: #1640) | engine |
| A reverse of another card type | 01121 | MM | none (design: #1640) | engine |
| One card that is both act and agenda | 01145 | DB | none (design: #1640) | engine |
| Cards from the collection | 01144, 01146, and the guide's Resolution 3 | DB | #75 for the log only | engine |
| Enforce uniqueness | 01041, 01054, 01082, with 01033, 01048 and 01117 already built | XP | #765 ingests the field; enforcement: none | engine |

### Timing

| Capability | Cards | First | Open issue | Threshold |
|---|---|---|---|---|
| "When an enemy spawns" | 01041, 01124 | XP | #366 is nearest | met |
| "After this enemy enters play" | 01169 | MM | #792, #645 | one |
| "After this enemy engages you" | 01181 | DB | none | one |
| This enemy evaded (01141); any enemy at your location evaded (01083) | 2 cards | MM | none | met as a wider scope on one pattern |
| A `when` ability on a condition the caller resolves: `EnemyDefeated` (01180), `AgendaAdvanced` (01145) | 2 cards | DB | none (ADR 0008) | engine, per condition |
| An act hears a location entered (01147); a location hears you leave (01151) | 2 cards | DB | none | engine, one each |
| Cancel a move | 01151 | DB | none | one |
| Delay a skill test that starts inside another | 01133, 01150, 01151, with 01050 or 01081 (both built) as the mover | MM | none | engine |
| A reaction that cancels an attack before its Forced ability | 01137, 01177, with Dodge 01023 (built) | MM | none | engine |
| Attack of opportunity before the played card leaves hand | 01177 | DB | #649 | engine |
| Remove doom before the reverse, not after | 01143 | DB | none (#572 is adjacent) | engine |

### Skill tests and chaos tokens

| Capability | Cards | First | Open issue | Threshold |
|---|---|---|---|---|
| Reveal another token | 01104, 01120 (both Hard / Expert), 01142 (both faces) | G (Hard) | none; #862 only mentions it | met |
| Reveal 2, choose 1, ignore the other | 01071 | XP | #366 is nearest | one |
| Reveal no token | 01085 | XP | none | one |
| Transform a token's modifier: double (01172), flip the sign (01056) | 2 cards | MM | none | met as a family |
| React to a token with a negative modifier | 01056 | XP | none | one |
| Investigate with another skill | 01152, 01153, 01154 | DB | none | constant |
| Each investigator tests, in player order | 01144 | DB | none | one |
| Repeat a choice per point failed by | 01158 | DB | none | one |

### Constants and lasting effects

| Capability | Cards | First | Open issue | Threshold |
|---|---|---|---|---|
| A health or sanity modifier that defeat reads | 01121b, 01157, 01182 | MM | none (#579 notes the text) | constant |
| A modifier on the card itself, scaled by investigators (01121b, 01157) or conditional (01175) | 3 cards | MM | #679 for 01175 | constant |
| Cannot discover or spend clues, while engaged | 01121b | MM | #821 for the condition | constant |
| Cannot be investigated | 01174 | MM | none | constant |
| Reduce a card's cost | 01132 | MM | none | constant |
| Massive | 01157 | DB | #652 | engine |
| Prey: most clues (01121b), lowest remaining sanity (01175), fewest cards (01177), lowest skill (01179, 01181; parser only) | 5 cards | MM | #1131 | constant |
| Until the end of the phase | 01042, 01068 | XP | none | met |
| Until the end of your turn | 01085 | XP | #572 | one |
| Blank an enemy's text box | 01068 | XP | none | one |

### Limits, attacks and the rest

| Capability | Cards | First | Open issue | Threshold |
|---|---|---|---|---|
| A usage limit on a location: per turn (01124, 01155), per game (01126, 01127, 01128, 01130, 01131), group per game (01134) | 8 cards | MM | #699 | engine |
| Peril | 01135, 01178 | MM | #138, #139 | engine |
| Gain surge while resolving | 01136 | MM | #1060 | engine |
| Modify the attack in progress: more harm (01177), redirect the damage (01082) | 2 cards | XP | #366 for 01082 | met only as a family |
| Move to a location | 01055, 01133, 01173, with 01050 and 01081 (built as natives) | MM | none | met already |
| The lead chooses in an encounter card's tie | 01174, and the nearest-enemy ties | MM | none | engine |
| An objective that counts unique Cultists in the victory display | 01123 | MM | none | one |
| Grant actions to another investigator | 01027 | XP | none | one |
| An ability that doesn't provoke | 01055 | XP | none | one |
| Damage equal to the margin, clamped | 01029 | XP | none | one |
| A filter that accepts either of two traits | 01129 | MM | none | one |

**Ways to close the larger ones**, named and not ranked:

- **Doom, clue and use movement:** one move effect over token holders (the architecture review's card 14), or one exit or effect per pair.
- **Scenario symbol effects:** a symbol can't run a native today. Either its effects become DSL, or `cards` registers a record or record-less native for the reference card, or `ScenarioModule` gains natives of its own.
- **A nested test:** queue it behind the running test and its action, as the FAQ says, or refuse the card that would start it.
- **Uniqueness:** enforce it when a card is played, or at every way into play (`glossary/Unique.md` also covers an encounter card displacing a player card).
- **Once per game on a location:** a counter in game state keyed by source and investigator, or usage state on the location itself.

## What the campaign guide asks for that cards also need

From `data/campaign-guides/night-of-the-zealot/`. Only the instructions whose capability a card or zone shares.

| Guide | Shared with |
|---|---|
| The Midnight Masks: *"Set the Cult of Umôrdhoth encounter set aside as a separate “Cultist deck,” and shuffle it."* | 01123's draw |
| *"search the gathered encounter sets for 1 copy of Acolyte and spawn it at Southside"* (2 players; 3 and 4 add Downtown, then Graveyard) | spawning at a named location; 01169's Forced ability triggers in setup, by its ruling |
| *"Choose one of the two Downtown locations and one of the two Southside locations at random"* | 01137's spawn (#578) |
| Both scenarios: *"If the Ghoul Priest is still alive: Shuffle it into the encounter deck."* | 01124's spawn replacement |
| Resolutions 1 and 2: *"record the name of each unique enemy still remaining in the Cultist deck or in play"* | `is_unique` (#765), the Cultist deck, 01146's reverse |
| The Devourer Below: *"place 1 doom on Agenda 1a"* (or 2, or 3) | exists (`native_cx.rs:417`) |
| *"Shuffle the 6 copies of Arkham Woods, choose 4 of them at random"* | 01150 to 01155 share one title and differ by subname (#579) |
| *"Add 1 [elder_thing] chaos token to the chaos bag for the remainder of the campaign."* | 01142's [elder_thing] |
| *"Each player discards 2 random cards from his or her starting hand."* | exists (`native_cx.rs:588`) |
| Resolution 3: *"Each investigator must search the collection for a random Madness weakness and add it to his or her deck."* | 01144's reverse |

Setup is `fn() -> GameState` and runs before anyone is seated (`scenario.rs`, `ScenarioModule::setup`), so the steps that depend on player count or the log have no input yet. That is #1638's question.

## Open issues against the map's test

The test: *observable in a 1–4 investigator Night of the Zealot campaign, at any difficulty, with the Core cards this phase implements.*

### In

| Issue | The case |
|---|---|
| #75 campaign log | 01146's reverse reads *"Cultists Who Got Away"*. |
| #138, #139 peril | Two investigators: one draws Hunting Shadow 01135, and the other may not advise or play a card. |
| #575 spawn cut at a period | Ruth Turner 01141 is drawn from the Cultist deck, and the engine rejects the draw. |
| #578 duplicate location names | First Bank of Arkham 01130 is in play, and "Wolf-Man" Drew 01137 looks for 01131. |
| #652 Massive | Umôrdhoth 01157 with two investigators at the Ritual Site attacks only one. |
| #670 spawn shapes | The first Acolyte 01169 or Wizard 01170 drawn is rejected. |
| #679 conditional constants | Screeching Byakhee 01175 engaged with Agnes at 4 remaining sanity stays at 3 fight. |
| #699 limits on a location | Southside 01126 refuses its ability; without the limit you could draw 3 every action. |
| #765 ingest `is_unique` and others | Resolution 1 records each *unique* Cultist; a Wizard in play must not be recorded. |
| #766 The Gathering's resolutions | They record nothing, so The Midnight Masks can't read whether the house burned. |
| #783 deck validator | An upgraded deck arrives from arkham.build with a card the investigator can't take. |
| #792 doom on an enemy | Acolyte 01169 enters play with 1 doom. |
| #862 difficulty | Any campaign not on Standard. |
| #1031 cost before attacks of opportunity | Herman Collins 01138: discarding 4 cards to Parley is refused today. |
| #1060 surge and peril on every draw | False Lead 01136 with no clues gains surge, and no second card is drawn. |
| #1062 Hospital Debts 01011 | Roland ends a scenario with fewer than 6 resources on it, and should earn 2 less experience. |
| #1100 which action is lost | Roland gives Daisy 2 actions with Police Badge 01027. With only additional actions left, she loses one to Blinding Light 01066: her own is Tome-only, the Badge's aren't. |
| #1131 unread prey | Young Deep One 01181 engages by tie-break instead of lowest [combat]. |
| #1138 live counts | Agnes attacks with Shrivelling 01060 and reveals a [skull]: she takes 1 horror, and her reaction may kill a Ghoul or Monster that the [skull] counted. |
| #1141 lethal both ways | An attack defeats Agnes by damage and horror at once; which trauma she takes now matters. |
| #1159 Trapped leaves enemies | A solo Roland advances act 1 with an enemy in the Study, and it stays at a location that is gone. |
| #1082 cards drawn in a window | Wendy fails, draws "Look what I found!" 01079 with Rabbit's Foot 01075, and isn't offered it. |
| #649 play and attack order | Yithian Observer 01177 attacks as you play a card; by its ruling that card can be the one discarded. |

**In, but only part of the issue:**

| Issue | The part, and the case |
|---|---|
| #366 replacement effects | Aquinnah 01082 redirects an attack's damage; Grotesque Statue 01071; Your House 01124. |
| #572 advance latch, turn scope | Will to Survive 01085 lasts until the end of your turn. |
| #579 corpus umbrella | `encounter_code`, `subname` and Massive. Not `permanent`, `exile` or `exceptional`, which no Core card has. |
| #1026 simultaneous choices | Dynamite Blast 01024 at two players asks in id order, not player order. The half about enemies defeated together gets its first possible observer in Goat Spawn 01180. |
| #1087 engagement | On Wings of Darkness 01173 at Rivertown disengages you and nothing re-engages. Also Umôrdhoth readying at the end of a turn. Not Aloof. |

**On the line:**

- **#1130** (order of two weaknesses drawn at once): Cryptic Research 01043 draws 3 cards. It needs two encounter-type weaknesses in one deck, which a campaign can produce after 01144's reverse.
- **#593** (doom placed with no event): the state is right, but doom appears on an Acolyte with nothing in the event log.
- **#417** (a resumed effect rejects when its precondition lapsed): Yithian Observer discarding the card being played is the nearest case. I did not trace it to a failure.
- **#821** (a constant `Restrict` with a condition): 01121b's prohibition is one, though the issue is about movement.
- **#1099** (the test announces [combat] after the player chose [intellect]): only the event log shows it.

**Refactors a phase-9 feature may consume**, none observable alone: #1085 (constants get their own type), #609 and #1083 (native conditions), #373 (attach to a location, with 01174), #290, #612, #1115.

### Out

| Issue | Why |
|---|---|
| #574 dash ingested as 0 | No Core enemy prints a dash. |
| #1133 Amnesia with two weaknesses | Dark Memory 01013 is the only Core weakness that stays in hand, one per deck. The Madness cards 01144 adds to hand resolve *"as if he or she had just drawn it"* (`glossary/Weakness.md`). |
| #1063 taboo text | Out of scope by the map. |
| #653 Aloof | No card in the 2016 Core set prints it. |
| #648 victory on other card types | No Core treachery, asset or event has Victory. |
| #673 base-value replacement | Dunwich cards only. |
| #577 X and no-cost | The card it names is from Dunwich (02010). |
| #759 Frozen in Fear and free Move abilities | No Core card prints one. |
| #1059 a designated Move | No Core card prints the bold word. |
| #1081 `TakeHarm` on triggered abilities | Aquinnah 01082's cost harms herself, not you. |
| #645 enters-play for every path | Its only new Core consumer is Acolyte, which #792 carries. |
| #700 readying other zones | No Core card in a threat area or attached to something exhausts. |
| #824 set-aside treacheries | Core sets aside enemies, assets and locations only. |
| #826 restrictions on a card at a location | No Core card put there has one. |
| #829 limits on granted abilities | No Core card grants one. |
| #1625 Rise to the Occasion | A Dunwich card. |
| #117, #174, #937 | Performance and internal structure. |
| #491, #492 | Prompt text and auto-picks; no rule is wrong. |
| #1485 | Server accounts. |
| #1488, #1629 to #1644 | Tracking and planning. |

## Architecture review claims, checked

The 2026-12-14 cards, against today's code.

- **Card 11, Gate J** says the sources don't spell out several tokens. **They do:** `glossary/Chaos_Tokens.md`, *"Resolving Multiple Revealed Chaos Tokens"* (FAQ 2.5). What is left is rules question 3. The field it names is now `token: TestToken`, still one token.
- **Card 14** counts "at least ten" cards needing a doom or clue move. Confirmed: 01120, 01134, 01136, 01142, 01143, 01148, 01156, 01169, 01170, 01171, and 01135 makes eleven. Its "40 exits" is 39 today.
- **Card 12** has Peter Warren and act 01148 as two consumers for a clue cost. Confirmed, and 01123 is a group form of it.
- **Card 13** lists ten cards as nine new constants. 01144's front and 01182's [willpower] need nothing new. 01182's sanity does.
- **Card 15**: the act-number read has its second consumer in 01145. Confirmed.
- **Card 16**: two natives for the move, and two more cards coming. Confirmed; Cat Burglar 01055 is a fifth.
- **Card 17**: the dig twice and the set-aside put twice in The Devourer Below. Confirmed.
- **A code comment is wrong.** `legality.rs:545` says *"No Core or Dunwich card in the corpus reaches this"* of limits on a location. Eight Core locations do.

## Rules questions for the maintainer

1. **Twisting Paths 01151, when the move happens inside a skill test.** *"When you move out of this location: Test [intellect] (3). If you fail, cancel the effects of the move."* The FAQ says *"the second skill test does not initiate until the first skill test has finished resolving"* (`glossary/Nested_Skill_Tests.md`). By then the move is over. Does it wait, or is it cancelled later?
2. **Dodge against "Wolf-Man" Drew 01137 and Yithian Observer 01177.** The rulings: *"it interrupts the initiation of the **Forced** effect and neither attack nor forced effect triggers."* The general rule: *"all forced abilities initiated in reference to that timing point must resolve before any [reaction] abilities"* (`glossary/Ability.md`). Is this an exception for cancelling an attack, or for these two cards?
3. **"Reveal another token" (01104, 01120, 01142).** FAQ 2.5 applies *"if an investigator is instructed to "resolve" multiple revealed chaos tokens"*. The cards say "reveal". Do both tokens' modifiers and effects apply? And does a second [cultist] on 01104 reveal a third?
4. **Who chooses, and who draws?** *"When investigators are forced to make a choice and there are multiple valid options, the lead investigator decides"* (`glossary/Choices_and_the_Grim_Rule.md`). Does that cover two equally near Cultists on 01171, or does the drawer choose? And 01121b's reverse follows *"the rules for drawing that encounter cardtype"*: no source names who draws it, which matters if two investigators tie for most clues.
5. **01145 once it is both act and agenda.** Its objective is *"If Umôrdhoth is defeated"*. Does it still take doom in the Mythos phase, and what would its printed 5 doom do? No source says.
6. **The Ghoul Priest at Your House 01124.** *"Spawn it here instead of at its normal location."* He has no spawn line, so he *"spawns engaged with the investigator who drew it"* (`glossary/Spawn.md`). Does he still engage the drawer if they are elsewhere?
7. **Dreams of R'lyeh 01182 at the limit.** It lowers sanity to your current horror. You have *"as much or more horror"* as sanity, so you are defeated (`glossary/Defeat.md`). Mental trauma is for an investigator *"defeated by taking horror"*, and you took none. Is there trauma?
8. **Amnesia with two weaknesses in hand (Gate W).** Not reachable with Core cards, as shown above. No vendored source covers it.

## Player cards (the 22 XP cards)

### 01026 Extra Ammunition

*1 XP · Supply.*

> Place 3 ammo tokens on a [[Firearm]] asset controlled by an investigator at your location.  

- **Today:** no. **Missing:** *add uses to a card in play* (`NativeCx` only spends or moves them, `native_cx.rs:452,479`), on a Firearm controlled by any investigator here.
- **Issue:** none.

### 01027 Police Badge

*2 XP · Item.*

> You get +1 [willpower].  
> [fast] While an investigator at your location is taking his or her turn, discard Police Badge: That investigator may take 2 additional actions this turn.  

- **Today:** the +1 [willpower] and the *discard* cost (`Cost::DiscardSelf`, `dsl.rs:1546`) are writable. **Missing:** *grant actions to another investigator*. `Effect::GainAdditionalAction` (`dsl.rs:2698`) grants to the controller, and the bearer may use this on another investigator's turn. The condition "an investigator at your location is taking their turn" is a native condition.
- **Issue:** none. With this card played, #1100 becomes reachable (see the issue list).

### 01028 Beat Cop

*2 XP · Ally. Police.*

> You get +1 [combat].  
> [fast] Exhaust Beat Cop and deal 1 damage to it: Deal 1 damage to an enemy at your location.  

Rulings (<https://arkhamdb.com/card/01028>):

> - You cannot use Beat Cop's ability after you assign lethal damage/horror to him (there is no Player Window to use [fast]free abilities in between assigning and applying damage).

- **Today:** the +1 [combat], the exhaust and the 1 damage are writable. **Missing:** *a harm cost paid by the source card*. `Cost::TakeHarm` (`dsl.rs:1569`) harms the investigator.
- **Issue:** none (#1031 and #1081 are both about `TakeHarm`).

### 01029 Shotgun

*4 XP · Item. Weapon. Firearm.*

> Uses (2 ammo).  
> [action] Spend 1 ammo: <b>Fight.</b> You get +3 [combat] for this attack. Instead of its standard damage, this attack deals 1 damage for each point you succeed by (to a minimum of 1, to a maximum of 5). If you fail and would damage another investigator, this attack deals 1 damage for each point you fail by (to a minimum of 1, to a maximum of 5).  

Rulings (<https://arkhamdb.com/card/01029>):

> - Only Shotgun's base damage it limited from 1 to 5, other card effects that provide damage bonuses ([Vicious Blow](https://arkhamdb.com/card/01025), [Lita Chantler](https://arkhamdb.com/card/01117)) can increase the damage total of the attack above 5.

- **Today:** the +3 [combat] and the ammo cost are writable. **Missing:** *damage equal to the margin, clamped 1 to 5, replacing the base 1*. `IntExpr` has no min or max (`dsl.rs:3559`), and an attack deals `1 + extra_damage` (`fight.rs:146`). The failed half needs the fail margin for the redirected hit (`fight.rs:237`). The ruling puts other bonuses outside the clamp.
- **Issue:** none.

### 01040 Magnifying Glass

*1 XP · Item. Tool.*

> Fast.  
> You get +1 [intellect] while investigating.  
> [fast] If there are no clues on your location: Return Magnifying Glass to your hand.  

- **Today:** the constant and the condition (`Quantity::CluesAtControllerLocation`) are writable. **Missing:** *return a card in play to hand*; no exit does it.
- **Issue:** none.

### 01041 Disc of Itzamna (Protective Amulet)

*2 XP · unique · Item. Relic.*

> [reaction] When a non-[[Elite]] enemy spawns at your location, discard Disc of Itzamna: Discard that enemy.  

Rulings (<https://arkhamdb.com/card/01041>):

> - The enemy is not defeated, so you do not add it to your Victory Display if it has victory points, and reactions to an enemy being defeated (e.g. [Roland Banks](https://arkhamdb.com/card/01001), [Evidence!](https://arkhamdb.com/card/01022)) do not trigger.

- **Today:** the discard is writable (`discard_from_play`, `native_cx.rs:559`, takes an enemy). **Missing:** *an enemy-spawn timing point*, in the `when` cell, carrying the spawned enemy; *uniqueness*.
- **Corpus:** `is_unique` and `subname` are dropped (`raw.rs:35,43`).
- **Issue:** spawn timing: none (#366 is the nearest). Uniqueness: #765 ingests the field, nothing enforces it.

### 01042 Encyclopedia

*2 XP · Item. Tome.*

> [action] Exhaust Encyclopedia: Choose an investigator at your location. That investigator gets +2 to a skill of your choice until the end of the phase.  

- **Today:** no. **Missing:** *a modifier that lasts until the end of the phase*, on a chosen investigator and a chosen skill. `Lifetime` is `SkillTest` or `Round` (`game_state.rs:599`), and recorded rows are read only during a test.
- **Issue:** none (#572 covers the turn lifetime only).

### 01043 Cryptic Research

*4 XP · Insight.*

> Fast. Play only during your turn.  
> Choose an investigator at your location. That investigator draws 3 cards.  

- **Today:** writable.
- **Issue:** none needed. Drawing 3 makes #1130 easier to reach.

### 01054 Leo De Luca (The Louisiana Lion)

*1 XP · unique · Ally. Criminal.*

> You may take an additional action during your turn.  

Rulings (<https://arkhamdb.com/card/01054>):

> - On the 'additional action': When spending actions during your turn, the first action you spend each turn takes up the 'additional' designation. If Leo De Luca is discarded mid-turn, you do not lose 1 action from your total pool of actions for the turn. If you then play a second copy of the card, you gain a further additional action.

*(Left out: rulings or examples that turn on cards this phase does not need; see `data/arkhamdb-faq/core/01054.md`.)*

- **Today:** writable, with the ability Leo De Luca 01048 already declares. **Missing:** *uniqueness* (01048 and 01054 share a title, so a deck can hold both).
- **Corpus:** `is_unique` and `subname` are dropped.
- **Issue:** #765 (ingestion); enforcement: none.

### 01055 Cat Burglar

*1 XP · Ally. Criminal.*

> You get +1 [agility].  
> [action] Exhaust Cat Burglar: Disengage from each enemy engaged with you and move to a connecting location. This action does not provoke attacks of opportunity.  

- **Today:** the +1 [agility], the disengage and the move are writable with a native. **Missing:** *an ability that does not provoke*. The exemption is decided by action kind and designator only (`take.rs:224`), and this ability prints neither.
- **Issue:** none. The move would be another *move to a location* consumer.

### 01056 Sure Gamble

*3 XP · Fortune. Insight.*

> Fast. Play after you reveal a chaos token with a negative modifier.  
> Switch that token's "-" to a "+".  

Rulings (<https://arkhamdb.com/card/01056>):

> - Sure Gamble works with special tokens that reference the scenario card ([skull][cultist][tablet][elder_thing]).

- **Today:** no. **Missing:** *a filter on the revealed token* (`EventPattern::ChaosTokenRevealed` carries none, `dsl.rs:1145`) and *a transform of a token's recorded modifier* (flip the sign; `modified_value.rs:68` says the row transform is not built). It must reach the scenario symbols too, and it switches off Hunting Nightgaunt's doubling (01172's ruling).
- **Issue:** none.

### 01057 Hot Streak

*4 XP · Fortune.*

> Gain 10 resources.  

- **Today:** writable. A test uses it as an unimplemented card (see *How to read this*).
- **Issue:** none needed.

### 01068 Mind Wipe

*1 XP · Spell.*

> Fast. Play after a phase begins.  
> Choose a non-[[Elite]] enemy at your location. Treat the chosen enemy's printed text box as if it were blank (except for [[Traits]]) until the end of the phase.  

Rulings (<https://arkhamdb.com/card/01068>):

> - **Victory: X** is a part of the enemy's printed text box. If you cast Mind Wipe on an enemy with victory points, and defeat that enemy, it will go into the discard pile, not into your victory display.
> - **Q:** Does [Mind Wipe](https://arkhamdb.com/card/01068) blank the damage and horror icons of an enemy? **A:** Damage and horror icons are not part of the enemy’s text box, so they are not blanked by Mind Wipe.

*(Left out: rulings or examples that turn on cards this phase does not need; see `data/arkhamdb-faq/core/01068.md`.)*

- **Today:** playing it after a phase begins is expressible (`EventPattern::PhaseStarted`, `dsl.rs:795`, one per phase). **Missing:** *blank an enemy's text box* (`BlankTarget` covers investigators only, `dsl.rs:2724`) *until the end of the phase*. An enemy's hunter, prey, retaliate and victory are fields copied onto it (`enemy.rs:68-82`), so a blank has to mask those as well as its abilities.
- **Issue:** none.
- **Rules:** `glossary/Blank.md` counts traits as part of the text box; the card exempts them.

### 01069 Blinding Light

*2 XP · Spell.*

> <b>Evade.</b> This evasion attempt uses [willpower] instead of [agility]. If you succeed, deal 2 damage to the enemy just evaded. If a [skull], [cultist], [tablet], [elder_thing], or [auto_fail] symbol is revealed during this evasion attempt, lose 1 action this turn and take 1 horror.  

Rulings (<https://arkhamdb.com/card/01069>):

> - The *"If a symbol is revealed..."* effect triggers during Step 3 of the [Skill Test Timing](../../data/rules-reference/rules/Appendix_II_Timing_and_Gameplay.md#skill-test-timing).

- **Today:** writable, as Blinding Light 01066 with 2 damage, *lose 1 action* and 1 horror.
- **Issue:** #1100 for which action is lost.

### 01070 Book of Shadows

*3 XP · Item. Tome.*

> You have 1 additional arcane slot.  
> [action] Exhaust Book of Shadows: Add 1 charge to a [[Spell]] asset you control.  

- **Today:** the slot is writable (`Effect::AdditionalSlots`). **Missing:** *add uses to a card in play* (the same gap as 01026).
- **Issue:** none.

### 01071 Grotesque Statue

*4 XP · Item. Relic.*

> Uses (4 charges). If Grotesque Statue has no charges, discard it.  
> [reaction] When you would reveal a chaos token, spend 1 charge: Reveal 2 chaos tokens instead of 1. Choose 1 of those tokens to resolve, and ignore the other.  

Rulings (<https://arkhamdb.com/card/01071>):

> - [reaction] If you use Grotesque Statue to 'ignore a chaos token', treat it as if you've never revealed that token, for purposes of effects that trigger if a specific symbol is revealed (e.g. [Blinding Light](https://arkhamdb.com/card/01066)).
> - **Q:** Can I trigger [Grotesque Statue](https://arkhamdb.com/card/01071)'s ability multiple times in one skill test? **A:** No. Each reaction triggered ability may be triggered only once each time the specified condition on the ability is met, and cannot react to itself. An investigator cannot trigger Grotesque Statue’s reaction ability multiple times for a single test. (September 2023)

*(Left out: rulings or examples that turn on cards this phase does not need; see `data/arkhamdb-faq/core/01071.md`.)*

- **Today:** no. **Missing:** *replace the reveal*: a timing point before the draw, two tokens drawn, one chosen, one ignored. A test holds one token (`continuation.rs:1649`), and the only reveal exit replaces it (`reveal.rs:102`). The charges and "if no charges, discard it" are ingested and work.
- **Issue:** #366 is the nearest. Its claim that no corpus card needs a replacement is now wrong.

### 01082 Aquinnah (The Forgotten Daughter)

*1 XP · unique · Ally.*

> [reaction] When an enemy attacks you, exhaust Aquinnah and deal 1 horror to her: Deal that enemy's damage to another enemy at your location, instead. (You still take horror dealt by the attack.)  

- **Today:** no. **Missing:** *a harm cost paid by the source card* (with 01028); *modify the attack in progress*: its damage goes to another enemy, its horror stays. `EnemyAttacks` can already be cancelled whole, not split. *Uniqueness*.
- **Corpus:** `is_unique` and `subname` are dropped.
- **Issue:** #366 for the replacement; the cost: none.

### 01083 Close Call

*2 XP · Fortune.*

> Fast. Play after a non-weakness, non-[[Elite]] enemy at your location is evaded.  
> Shuffle that enemy into the encounter deck.  

- **Today:** no. **Missing:** *hear any enemy evaded at your location*: `EventPattern::EnemyEvaded` (`dsl.rs:1100`) hears your own evades; *shuffle an enemy in play into the encounter deck*, which no exit does. The non-weakness, non-Elite filter can be a native condition.
- **Issue:** none.

### 01084 Lucky!

*2 XP · Fortune.*

> Fast. Play when you would fail a skill test.  
> Get +2 to your skill value for that test. Draw 1 card.  

Rulings (<https://arkhamdb.com/card/01084>):

> - The "When you would fail a skill test" triggering condition comes before the "After you fail a skill test" triggering condition, so you cannot play Lucky! after you use [Rabbit’s Foot](https://arkhamdb.com/card/01075) or play ["Look what I found!"](https://arkhamdb.com/card/01079).
> - If you reveal an Auto-Fail token, your total skill value is considered to be 0, all modifiers are ignored.

- **Today:** writable, as Lucky! 01080 plus a draw.
- **Issue:** none needed.

### 01085 Will to Survive

*3 XP · Spirit.*

> Fast. Play only during your turn.  
> Until the end of your turn, do not reveal chaos tokens for any skill tests you perform.  

- **Today:** no. **Missing:** *a test with no token revealed* and *until the end of your turn* as a lifetime.
- **Issue:** #572 for the lifetime; the skipped reveal: none.

### 01094 Bulletproof Vest

*3 XP · Item. Armor.*

No printed text.

- **Today:** writable: a record with an empty ability list, as Leather Coat 01072 has. It **does** need the record, because `is_playable` is asked of deck cards.
- **Issue:** none needed.

### 01095 Elder Sign Amulet

*3 XP · Item. Relic.*

No printed text.

- **Today:** writable, as 01094.
- **Issue:** none needed.

## The Gathering: what is left

### 01104 The Gathering

> Easy / Standard  
> [skull] -X. X is the number of [[Ghoul]] enemies at your location.  
> [cultist] -1. If you fail, take 1 horror.  
> [tablet] -2. If there is a [[Ghoul]] enemy at your location, take 1 damage.  

Reverse:

> Hard / Expert  
> [skull] -2. If you fail, after this skill test, search the encounter deck and discard pile for a [[Ghoul]] enemy, and draw it. Shuffle the encounter deck.  
> [cultist] Reveal another token. If you fail, take 2 horror.  
> [tablet] -4. If there is a [[Ghoul]] enemy at your location, take 1 damage and 1 horror.  

- **Today:** Easy / Standard is built (`the_gathering.rs:159`). On Hard / Expert the [tablet] is writable. **Missing:** [skull] *search the encounter deck and discard pile and draw*, after the test; [cultist] *reveal another token*.
- **Corpus:** reference cards are skipped on purpose; symbol effects are scenario code.
- **Issue:** #862 (the face), #1138 (the live [skull] count). The search and the second token: none of their own.

### 01111 Study

No printed text.

- **Today:** nothing to write. Every number and keyword it prints is corpus metadata the engine already reads, so it needs no module.
- **Corpus:** `double_sided` and `encounter_position` are not carried (#579); nothing here reads them.

### 01112 Hallway

No printed text.

- **Today:** nothing to write. Every number and keyword it prints is corpus metadata the engine already reads, so it needs no module.
- **Corpus:** `double_sided` and `encounter_position` are not carried (#579); nothing here reads them.

### 01116 Ghoul Priest

*Humanoid. Monster. Ghoul. Elite.*

> <b>Prey</b> - Highest [combat].  
> Hunter. Retaliate.  

- **Today:** nothing to write. Every number and keyword it prints is corpus metadata the engine already reads, so it needs no module. The Gathering already puts it into play.
- **Issue:** it returns in both later scenarios; see 01124.

### 01118 Flesh-Eater

*Humanoid. Monster. Ghoul.*

> <b>Spawn</b> - Attic.  

Rulings (<https://arkhamdb.com/card/01118>):

> - If an enemy should spawn at a location that is not currently in play (i.e. while you're at the Study), place that enemy card into the encounter discard pile without any further effects.

- **Today:** nothing to write. Every number and keyword it prints is corpus metadata the engine already reads, so it needs no module.

### 01119 Icy Ghoul

*Humanoid. Monster. Ghoul.*

> <b>Spawn</b> - Cellar.  

Rulings (<https://arkhamdb.com/card/01119>):

> - If an enemy should spawn at a location that is not currently in play (i.e. while you're at the Study), place that enemy card into the encounter discard pile without any further effects.

- **Today:** nothing to write. Every number and keyword it prints is corpus metadata the engine already reads, so it needs no module.

### 01159 Swarm of Rats

*Creature.*

> Hunter.  

- **Today:** nothing to write. Every number and keyword it prints is corpus metadata the engine already reads, so it needs no module. Rats are used only by The Gathering.

### 01160 Ghoul Minion

*Humanoid. Monster. Ghoul.*

No printed text.

- **Today:** nothing to write. Every number and keyword it prints is corpus metadata the engine already reads, so it needs no module.

### 01161 Ravenous Ghoul

*Humanoid. Monster. Ghoul.*

> <b>Prey</b> - Lowest remaining health.  

- **Today:** nothing to write. Every number and keyword it prints is corpus metadata the engine already reads, so it needs no module.

## The Midnight Masks

### 01120 The Midnight Masks

> Easy / Standard  
> [skull]: -X. X is the highest number of doom on a [[Cultist]] enemy in play.  
> [cultist]: -2. Place 1 doom on the nearest [[Cultist]] enemy.  
> [tablet]: -3. If you fail, place 1 of your clues on your location.  

Reverse:

> Hard / Expert  
> [skull]: -X. X is the total number of doom in play.  
> [cultist]: -2. Place 1 doom on each [[Cultist]] enemy in play. If there are no [[Cultist]] enemies in play, reveal another token.  
> [tablet]: -4. If you fail, place all your clues on your location.  

- **Today:** the modifiers are writable, and [skull] can be computed at reveal as The Gathering's is (`the_gathering.rs:159`). **Missing, Easy / Standard:** *doom on an enemy*, *the nearest enemy*, *clues from an investigator to a location*. **Missing, Hard / Expert:** *doom on an enemy*, *reveal another token*, the clue move. Read live, both [skull]s need *count enemies, or the doom on them*. A symbol's effect can't be a native today: natives are found on a card's record (`card_registry.rs:346`), and `cards::REGISTRY` has none without a card.
- **Issue:** #862, #1138, #792. Nearest, the clue move and the second token: none.

### 01121a Predator or Prey?

> [action]: <b>Resign.</b> You don't want to risk taking too long, so you head to safety with the information you've gathered.  

- **Today:** the front is writable (Resign). **Missing:** *an agenda whose reverse is an enemy*; when it advances, 01121b enters play.
- **Issue:** none (#1640 is the design ticket).

### 01121b The Masked Hunter (Silently Stalking)

*unique · Humanoid. Cultist. Elite.*

> <b>Spawn</b> - Engaged with Prey.  
> <b>Prey</b> - Most clues.  
> Hunter.  
> The Masked Hunter gets +2 health per investigator.  
> While you are engaged with The Masked Hunter, you cannot discover or spend clues.  

- **Today:** no. **Missing:** *spawn engaged with its prey*; *prey "Most clues"*; *a health modifier that defeat reads*, on itself and scaled by the number of investigators; *a conditional prohibition* on discovering and spending clues. Its readers would be the discovery (`evaluator.rs:2103`), the act's group spend and any clue cost.
- **Corpus:** spawn is `Unrepresented("Engaged with Prey")`, which the engine rejects (`encounter.rs:403`); prey is `Default`; the "+2 health" is in no ingestion note; `is_unique`, `subname` dropped.
- **Issue:** #670, #1131, #821 (a conditional `Restrict`); #579 notes the health text. Defeat ignoring the modifier: none.

### 01122 Time Is Running Short

> [action]: <b>Resign.</b> You don't want to risk taking too long, so you head to safety with the information you've gathered.  

Reverse, *The Clock Strikes Midnight*:

> <b>(→R2)</b>  

- **Today:** writable: Resign, and `Effect::ReachResolution` on the reverse.
- **Issue:** none needed.

### 01123 Uncovering the Conspiracy

> [action] The investigators spend 2 clues per investigator, as a group: Draw the top card of the Cultist deck.  
> <b>Objective</b> - Find as many unique [[Cultist]] enemies as you can and add them to the victory display. If there are 6 unique [[Cultist]] enemies in the victory display, advance. (Note: Not all 6 of them are in the Cultist deck.)  

Reverse, *Secrets Unveiled*:

> <b>(→R1)</b>  

Rulings (<https://arkhamdb.com/card/01123>):

> - Note that this Act only refers to [Unique](https://arkhamdb.com/card/01170) cultists. [Acolyte](https://arkhamdb.com/card/01169) and [Wizard of the Order](https://arkhamdb.com/card/01170) don't count.

- **Today:** the reverse is writable. **Missing:** *a clue cost paid as a group* outside an act advance (`clue_allocation.rs` serves the two advance sites and then advances); *a second deck*; *an objective that counts the victory display* and distinguishes unique enemies.
- **Corpus:** `is_unique` is what the objective counts, and it is dropped.
- **Issue:** #765 for the field; the rest: none.

### 01124 Your House

*Arkham.*

> <b>Forced</b> - When the Ghoul Priest spawns: Spawn it here instead of at its normal location.  
> [action]: Draw 1 card and gain 1 resource. (Limit once per turn.)  

- **Today:** the action's effects are writable. **Missing:** *an enemy-spawn timing point* that can replace the location; *a usage limit on a location* (`legality.rs:553` refuses it).
- **Issue:** #699 (limit); #366 is nearest for the spawn. The Ghoul Priest prints no spawn line, see rules question 6.

### 01125 Rivertown

*Arkham. Central.*

No printed text.

- **Today:** nothing to write. Every number and keyword it prints is corpus metadata the engine already reads, so it needs no module.

### 01126 Southside (Historical Society)

*Arkham.*

> [action]: Draw 3 cards. (Limit once per game.)  

- **Today:** the effect (draw 3) is writable. **Missing:** *a usage limit on a location*, *once per game* (`UsagePeriod` has no `Game`, `dsl.rs:1622`).
- **Issue:** #699.
- **Corpus:** two cards named Southside, so a spawn line naming it would be ambiguous (#578); no Core enemy prints one.

### 01127 Southside (Ma's Boarding House)

*Arkham.*

> [action]: Search your deck for an [[Ally]] asset and add it to your hand. Shuffle your deck. (Limit once per game.)  

- **Today:** the effect (the Ally search) is writable. **Missing:** *a usage limit on a location*, *once per game* (`UsagePeriod` has no `Game`, `dsl.rs:1622`).
- **Issue:** #699.

### 01128 St. Mary's Hospital

*Arkham.*

> [action]: Heal 3 damage. (Limit once per game.)  

- **Today:** the effect (heal 3 damage) is writable. **Missing:** *a usage limit on a location*, *once per game* (`UsagePeriod` has no `Game`, `dsl.rs:1622`).
- **Issue:** #699.

### 01129 Miskatonic University

*Arkham.*

> [action]: Search the top 6 cards of your deck for a [[Tome]] or [[Spell]] card and add it to your hand. Shuffle your deck.  

- **Today:** the search of the top 6 is expressible. **Missing:** *a card filter that accepts either of two traits*: `CardFilter` holds one (`dsl.rs:2764`).
- **Issue:** none.

### 01130 Downtown (First Bank of Arkham)

*Arkham.*

> [action]: Gain 3 resources. (Limit once per game.)  

- **Today:** the effect (gain 3 resources) is writable. **Missing:** *a usage limit on a location*, *once per game*.
- **Issue:** #699.
- **Corpus:** one of two cards named Downtown; see 01137.

### 01131 Downtown (Arkham Asylum)

*Arkham.*

> [action]: Heal 3 horror. (Limit once per game.)  

- **Today:** the effect (heal 3 horror) is writable. **Missing:** *a usage limit on a location*, *once per game*.
- **Issue:** #699.
- **Corpus:** one of two cards named Downtown; see 01137.

### 01132 Easttown

*Arkham.*

> While you are in Easttown, reduce the cost of each [[Ally]] asset you play by 2.  

- **Today:** no. **Missing:** *a cost reduction*. `initiation.rs:215` says cost modifiers are not modelled.
- **Issue:** none.

### 01133 Graveyard

*Arkham.*

> <b>Forced</b> - After you enter the Graveyard: Test [willpower] (3). If you fail, you must either take 2 horror or move to Rivertown.  

Rulings (<https://arkhamdb.com/card/01133>):

> - If there are any ready enemies in the Graveyard when you move there, they will engage you even before the **Forced** ability resolves. So if you fail the test and choose to move to Rivertown, they will move with you.
> - If a card effect instructs you to move, you do not need to spend an action, and it doesn't provoke attacks of opportunity.

- **Today:** writable with a native for the move. The ruling's order (enemies engage first) already holds. **But:** if a card moves you here during a skill test, the Forced test is a second test, and the engine rejects the whole action (`skill_test.rs:383`). Survival Instinct 01081 does that.
- **Issue:** *delay a nested test*: none. *Move to a location*: none.

### 01134 Northside

*Arkham.*

> [action] Spend 5 resources: Gain 2 clues from the token pool. (Group limit once per game.)  

- **Today:** the 5-resource cost is writable. **Missing:** *clues from the token pool to an investigator*; *a group limit once per game* on a location.
- **Issue:** #699 for the limit; the clues: none.

### 01135 Hunting Shadow

*Curse.*

> Peril.  
> <b>Revelation</b> - You must either (choose one): Spend 1 clue or take 2 damage.  

- **Today:** the 2 damage and the choice are writable. **Missing:** *spend a clue as an effect*; *peril*.
- **Corpus:** Peril is dropped (`clauses.rs:98`).
- **Issue:** #138, #139; the clue: none.

### 01136 False Lead

> <b>Revelation</b> - If you have no clues, False Lead gains surge. If you have 1 or more clues, test [intellect] (4). For each point you fail by, place 1 of your clues on your location.  

- **Today:** the test is writable. **Missing:** *gain surge while resolving*: the engine reads surge from the metadata before the Revelation (`encounter.rs:795`); *clues from an investigator to a location*, one per point failed by (`Quantity::SkillTestFailedBy` gives the number).
- **Corpus:** "gains surge" is in no ingestion note.
- **Issue:** #1060; the clue move: none.

### 01137 "Wolf-Man" Drew (The Cannibal)

*unique · Humanoid. Cultist.*

> <b>Spawn</b> - Downtown.  
> <b>Forced</b> - When "Wolf-Man" Drew attacks: Heal 1 damage from him.  

Rulings (<https://arkhamdb.com/card/01137>):

> - If you play [Dodge](https://arkhamdb.com/card/01023) or [Hypnotic Gaze](https://arkhamdb.com/card/02153) on ["Wolf-Man" Drew](https://arkhamdb.com/card/01137)'s attack, it interrupts the initiation of the **Forced** effect and neither attack nor forced effect triggers.

- **Today:** the attack timing is expressible. **Missing:** *heal an enemy*; *spawn at whichever Downtown is in play*; *a reaction that cancels an attack before its Forced* (the ruling). The engine resolves the Forced ability first (`emit.rs:929`).
- **Corpus:** the spawn resolves to 01131 even when 01130 is the Downtown in play; `is_unique`, `subname` dropped.
- **Issue:** #578 (spawn); healing and the Dodge order: none.

### 01138 Herman Collins (The Undertaker)

*unique · Humanoid. Cultist.*

> <b>Spawn</b> - Graveyard.  
> [action] Choose and discard 4 cards from your hand: <b>Parley.</b> Add Herman Collins to the victory display.  

Rulings (<https://arkhamdb.com/card/01138>):

> - Using the **Parley** ability to add this enemy to your victory display does not count as defeating this enemy (for purposes of [Roland](https://arkhamdb.com/card/01001)'s ability, [Evidence!](https://arkhamdb.com/card/01022), etc).
> - Defeating this enemy as normal will also add it to your victory display.

- **Today:** Parley is expressible. **Missing:** *a hand-discard cost of 4, on an [action] ability*. `Cost::DiscardCardFromHand` is exactly one card (`dsl.rs:1531`), and on an action it is refused (`legality.rs:504`). *Add an enemy to the victory display*: only a defeat does it (`leave_play.rs:225` is crate-private).
- **Corpus:** `is_unique`, `subname` dropped.
- **Issue:** #1031 (its place before attacks of opportunity; the card is refused under that TODO); the count and the victory display: none.

### 01139 Peter Warren (The Occult Professor)

*unique · Humanoid. Cultist.*

> <b>Spawn</b> - Miskatonic University.  
> [action] Spend 2 clues: <b>Parley.</b> Add Peter Warren to the victory display.  

Rulings (<https://arkhamdb.com/card/01139>):

> - Using the **Parley** ability to add this enemy to your victory display does not count as defeating this enemy (for purposes of [Roland](https://arkhamdb.com/card/01001)'s ability, [Evidence!](https://arkhamdb.com/card/01022), etc).
> - Defeating this enemy as normal will also add it to your victory display.

- **Today:** no. **Missing:** *a clue cost* (`Cost` has none, `dsl.rs:1514`); *add an enemy to the victory display*.
- **Corpus:** `is_unique`, `subname` dropped.
- **Issue:** none for either.

### 01140 Victoria Devereux (The Collector)

*unique · Humanoid. Cultist.*

> <b>Spawn</b> - Northside.  
> [action] Spend 5 resources: <b>Parley.</b> Add Victoria Devereux to the victory display.  

Rulings (<https://arkhamdb.com/card/01140>):

> - Using the **Parley** ability to add this enemy to your victory display does not count as defeating this enemy (for purposes of [Roland](https://arkhamdb.com/card/01001)'s ability, [Evidence!](https://arkhamdb.com/card/01022), etc).
> - Defeating this enemy as normal will also add it to your victory display.

- **Today:** the 5-resource cost and Parley are writable. **Missing:** *add an enemy to the victory display*.
- **Corpus:** `is_unique`, `subname` dropped.
- **Issue:** none.

### 01141 Ruth Turner (The Mortician)

*unique · Humanoid. Cultist.*

> <b>Spawn</b> - St. Mary's Hospital.  
> <b>Forced</b> - After Ruth Turner is evaded: Add her to the victory display.  

Rulings (<https://arkhamdb.com/card/01141>):

> - Adding this enemy to the victory display via its **Forced** ability does not count as defeating this enemy (for purposes of [Roland](https://arkhamdb.com/card/01001)'s ability, [Evidence!](https://arkhamdb.com/card/01022), etc).
> - Defeating this enemy as normal will also add it to your victory display.

- **Today:** no. **Missing:** *"this enemy" as the scope of an evade* (`trigger_scan.rs:863` passes every evade); *add an enemy to the victory display*.
- **Corpus:** the spawn line is cut at "St", so the engine rejects the draw; `is_unique`, `subname` dropped.
- **Issue:** #575 (spawn); the rest: none.

## Dark Cult, Nightgaunts, Locked Doors

### 01169 Acolyte

*Humanoid. Cultist.*

> <b>Spawn</b> - Any empty location.  
> <b>Forced</b> - After Acolyte enters play: Place 1 doom on it.  

Rulings (<https://arkhamdb.com/card/01169>):

> - Acolyte's **Forced** ability triggers during setup.

- **Today:** no. **Missing:** *spawn at any empty location*, chosen by the investigator spawning it; *an enemy hears itself enter play* (setup included); *doom on an enemy*.
- **Corpus:** spawn is `Unrepresented`, so the engine rejects the draw.
- **Issue:** #670, #792 (which lists the timing), #645 (the same timing for assets).

### 01170 Wizard of the Order

*Humanoid. Cultist.*

> <b>Spawn</b> - Any empty location.  
> Retaliate.  
> <b>Forced</b> - At the end of the mythos phase: Place 1 doom on Wizard of the Order.  

- **Today:** Retaliate and the end-of-Mythos timing work. **Missing:** *spawn at any empty location*; *doom on an enemy*.
- **Corpus:** spawn is `Unrepresented`, so the engine rejects the draw.
- **Issue:** #670, #792.

### 01171 Mysterious Chanting

*Hex.*

> <b>Revelation</b> - Place 2 doom on the nearest [[Cultist]] enemy. If there are no [[Cultist]] enemies in play, search the encounter deck and discard pile for a [[Cultist]] enemy and draw it. Shuffle the encounter deck.  

Rulings (<https://arkhamdb.com/card/01171>):

> - You either place 2 doom on an existing ***Cultist*** enemy, or search for a new ***Cultist*** enemy of your choice, but not both.
> - **Q:** If an enemy is in a location with no valid path to your location, can it still be the "nearest" enemy purposes of cards like [Mysterious Chanting](https://arkhamdb.com/card/01171) or [Dance of the Yellow King](https://arkhamdb.com/card/03097)? **A:** Even if it has no valid path to an investigator, an enemy can still qualify as the "nearest" enemy if there are no other enemies in play that are nearer. That said, an effect that requires an enemy to track a path to an investigator (such as Dance of the Yellow King) would not cause an enemy to move if there is no valid path. - FAQ v1.2, Jan 2018.

- **Today:** no. **Missing:** *doom on an enemy*; *the nearest enemy* (one with no path still counts, by the ruling); *search the encounter deck and discard pile and draw*, the drawer choosing.
- **Issue:** #792, #1060 (surge and peril on the draw); nearest and the search: none.

### 01172 Hunting Nightgaunt

*Monster. Nightgaunt.*

> Hunter.  
> While attempting to evade Hunting Nightgaunt, double the negative modifier of each revealed chaos token.  

Rulings (<https://arkhamdb.com/card/01172>):

> - The ability works with special tokens that reference the scenario card.
> - The ability ceases to apply if you play [Sure Gamble](https://arkhamdb.com/card/01056).

- **Today:** Hunter works. **Missing:** *a transform of a token's recorded modifier* (double the negatives), while evading this enemy. The gap is named at `modified_value.rs:68`.
- **Issue:** none.

### 01173 On Wings of Darkness

> <b>Revelation</b> - Test [agility] (4). If you fail, take 1 horror and 1 damage. Then, disengage with each non-[[Nightgaunt]] enemy engaged with you and move to a [[Central]] location.  

Rulings (<https://arkhamdb.com/card/01173>):

> - If you pass the test, nothing happens.
> - If you fail the test, you take 1 damage and 1 horror, then move to [Rivertown](https://arkhamdb.com/card/01125).

- **Today:** writable: a test, `deal_harm`, a disengage for each non-Nightgaunt, and a native move to the Central location. **But:** at Rivertown already, there is no move, so the enemies you disengaged are not re-engaged.
- **Issue:** #1087 for that case; *move to a location*: none.

### 01174 Locked Door

*Obstacle.*

> <b>Revelation</b> - Attach to the location in play with the most clues, and without a Locked Door attached.  
> The attached location cannot be investigated.  
> [action]: Test [combat] (4) to break down the door or [agility] (4) to pick the lock. If you succeed, discard Locked Door.  

Rulings (<https://arkhamdb.com/card/01174>):

> - Attach this card to the location with the most clues *among those* that do not have a Locked Door attached.
> - If all revealed locations don't have any clues on them, you can choose to attach Locked Door to an unrevealed location.

- **Today:** the [action] is writable (a choice of two tests, then discard). **Missing:** *a location that cannot be investigated*; *the lead breaks a tie*: a native's choice is put to the controller (`choice.rs:231`), and the FAQ gives this one to the lead (`glossary/Choices_and_the_Grim_Rule.md`, which uses this card).
- **Issue:** #373 is next to the attachment; the rest: none.

## The Devourer Below

### 01142 The Devourer Below

> Easy / Standard  
> [skull]: -X. X is the number of [[Monster]] enemies in play.  
> [cultist]: -2. Place 1 doom on the nearest enemy.  
> [tablet]: -3. If there is a [[Monster]] enemy at your location, take 1 damage.  
> [elder_thing]: -5. If there is an [[Ancient One]] enemy in play, reveal another token.  

Reverse:

> Hard / Expert  
> [skull]: -3. If you fail, after this skill test, search the encounter deck and discard pile for a [[Monster]] enemy, and draw it. Shuffle the encounter deck.  
> [cultist]: -4. Place 2 doom on the nearest enemy.  
> [tablet]: -5. If there is a [[Monster]] enemy at your location, take 1 damage and 1 horror.  
> [elder_thing]: -7. If there is an [[Ancient One]] enemy in play, reveal another token.  

- **Today:** the modifiers and the [tablet] on both faces are writable. **Missing, Easy / Standard:** *count enemies* read live; *doom on an enemy*; *the nearest enemy*; *reveal another token*. **Missing, Hard / Expert:** *search the encounter deck and discard pile and draw*; doom; nearest; the second token.
- **Issue:** #862, #1138, #792. Nearest, the search and the second token: none.

### 01143 The Arkham Woods

No printed text on the front.

Reverse, *Death to the Intruders*:

> Shuffle the encounter discard pile into the encounter deck and discard cards from the top until a [[Monster]] enemy is discarded. Spawn that enemy in the Main Path. Then, place 1 doom on that enemy.  

- **Today:** the front prints nothing. **Missing:** *dig the encounter deck for an enemy and spawn it at a location*; *doom on an enemy*. Also, the engine clears doom **after** the reverse resolves (`advance_reverse.rs:121`), so the doom this places would be wiped once enemies hold doom. The rule removes doom first (`glossary/Act_Deck_and_Agenda_Deck.md`, step 1).
- **Issue:** #792 (doom). The dig and the clearing order: none (#572's advance latch is next to the latter).

### 01144 The Ritual Begins

> Each enemy gets +1 fight and +1 evade.  

Reverse, *The Will of Umôrdhoth*:

> In player order, each investigator must test [willpower] (6). Each investigator who fails must search his or her collection for a random basic [[Madness]] weakness and add it to his or her hand.  

Rulings (<https://arkhamdb.com/card/01144>):

> - Whenever you are randomly selecting a weakness, you should select it from the same pool of weaknesses you had when creating your deck.

- **Today:** the front is writable (`ModifierAudience::EachEnemy`, `dsl.rs:2927`). **Missing on the reverse:** *each investigator tests, in player order* (`Effect::SkillTest` tests the controller, `dsl.rs:2344`); *a random basic Madness weakness from the pool*, into hand. `glossary/Weakness.md` then resolves it as if drawn and keeps it in the deck for the campaign.
- **Issue:** #75 for what a campaign carries; the rest: none.

### 01145 Vengeance Awaits

> <b>Forced</b> - When this agenda advances:  
> - If the investigators are at Act 1, put the set-aside Ritual Site into play and spawn the set-aside Umôrdhoth there.  
> - If the investigators are at Act 2 or 3, discard all enemies at the Ritual Site and spawn the set-aside Umôrdhoth there.  

Reverse, *The Devourer Below*:

> <b>Revelation</b> - Replace the current Act and Agenda with The Devourer Below. This card is both the current Act and the current Agenda.  
> <b>Objective</b> - If Umôrdhoth is defeated, <b>(→R2)</b>  

- **Today:** discarding the enemies and putting the set-aside cards into play are expressible. **Missing:** *an ability in the `when` cell of an agenda advance*, which is refused today (`emit.rs:591`); *a card that is both act and agenda*, whose enemy's defeat is the objective. It is the last agenda and its reverse does not end the game, so the engine's end-of-deck assertion would fire (`advance_reverse.rs:136`). "At Act 1 / 2 or 3" is a native condition, as They're Getting Out! 01107's is.
- **Issue:** none (#1640 is the design ticket).

### 01146 Investigating the Trail

No printed text on the front.

Reverse, *Unveiling the Plan*:

> Put the set-aside Ritual Site into play if it is not already in play.  
> Search the collection for each enemy recorded in your Campaign Log under "Cultists Who Got Away," and spawn those enemies at the Main Path.  

- **Today:** putting the Ritual Site into play if absent is expressible. **Missing:** *cards from the collection*, named by the campaign log, *spawned at a location*.
- **Issue:** #75 (the log); the rest: none.

### 01147 Into the Darkness

> <b>Objective</b> - If an investigator enters the Ritual Site, advance.  

Reverse, *Last Rites*:

> Shuffle the encounter discard pile into the encounter deck. Discard cards from the top of the encounter deck until 1 enemy is discarded (2 enemies instead if there are 3 or more players in the game). Spawn each discarded enemy at the Ritual Site.  

- **Today:** no. **Missing:** *an act that hears a location being entered*: `EnteredLocation` reaches only the entered location's card (`trigger_scan.rs:730`); *dig the encounter deck and spawn at a location*, one or two enemies by player count.
- **Issue:** none.

### 01148 Disrupting the Ritual

> [action] Spend 1 clue: Test [willpower] (3) or [agility] (3). If you succeed, place 1 clue on this Act.  
> <b>Objective</b> - If there are 2 clues per investigator on this Act, advance.  

Reverse, *The Ritual Is Broken*:

> <b>(→R1)</b>  

Rulings (<https://arkhamdb.com/card/01148>):

> - First you spend 1 clue by returning it to the token bank. Then, if you succeed the test, place 1 clue on the act card from the token bank.
> - Your investigator doesn't need to be at the [Ritual Site](https://arkhamdb.com/card/01156) in order to activate the ability of this act card.

- **Today:** the choice of two tests and the reverse are writable. **Missing:** *a clue cost*; *clues on the act* (`Act` holds none, `game_state.rs:320`); an objective that counts them.
- **Issue:** none.

### 01149 Main Path

*Woods.*

> The Main Path is connected to each other [[Woods]] location.  
> [action]: <b>Resign.</b> "There's nothing we can do to stop them!" You flee from the woods, leaving Arkham to its grisly fate.  

- **Today:** writable: Resign. Connections are the scenario's `LAYOUT`.
- **Issue:** none needed.

### 01150 Arkham Woods (Unhallowed Ground)

*Woods.*

> <b>Forced</b> - After you enter this location: Test [willpower] (4). If you fail, take 1 horror and 1 damage.  

- **Today:** writable with a native for the simultaneous 1 damage and 1 horror (`deal_harm`, `native_cx.rs:271`). It meets the nested-test rejection described at 01133.
- **Issue:** *delay a nested test*: none.

### 01151 Arkham Woods (Twisting Paths)

*Woods.*

> <b>Forced</b> - When you move out of this location: Test [intellect] (3). If you fail, cancel the effects of the move.  

Rulings (<https://arkhamdb.com/card/01151>):

> - This effect can cancel a normal **Move** action, as well as any card effect that would move an investigator.

- **Today:** no. **Missing:** *a location that hears you leave it* (`LeftLocation` reaches only its attachments, `trigger_scan.rs:734`); *cancel a move*: `move.rs:297` says a departure that doesn't land would still resolve the arrival; and *delay a nested test* (rules question 1).
- **Issue:** none.

### 01152 Arkham Woods (Old House)

*Woods.*

> This location is investigated using [willpower] instead of the skill indicated by the investigation attempt.  

- **Today:** no. **Missing:** *investigate with another skill* ([willpower]). The investigation is hard-coded to [intellect] (`skill_test.rs:278`).
- **Issue:** none.

### 01153 Arkham Woods (Cliffside)

*Woods.*

> This location is investigated using [agility] instead of the skill indicated by the investigation attempt.  

- **Today:** no. **Missing:** *investigate with another skill* ([agility]). The investigation is hard-coded to [intellect] (`skill_test.rs:278`).
- **Issue:** none.

### 01154 Arkham Woods (Tangled Thicket)

*Woods.*

> This location is investigated using [combat] instead of the skill indicated by the investigation attempt.  

- **Today:** no. **Missing:** *investigate with another skill* ([combat]). The investigation is hard-coded to [intellect] (`skill_test.rs:278`).
- **Issue:** none.

### 01155 Arkham Woods (Quiet Glade)

*Woods.*

> [action]: Heal 1 damage or heal 1 horror. (Limit once per turn.)  

- **Today:** the healing is writable. **Missing:** *a usage limit on a location* (once per turn).
- **Issue:** #699.

### 01156 Ritual Site

*Cave.*

> <b>Forced</b> - At the end of the round, if there are fewer than 2 clues per investigator on Ritual Site: Add clues to it until it has 2 clues per investigator on it.  

- **Today:** the round-end timing is expressible, and the comparison can be a native condition. **Missing:** *clues from the token pool to a location*.
- **Issue:** none.

### 01157 Umôrdhoth (The Devourer Below)

*unique · Ancient One. Elite.*

> Hunter. Massive.  
> Umôrdhoth gets +4 health per investigator.  
> <b>Forced</b> - At the end of each investigator's turn: Ready Umôrdhoth.  
> [action] If you control Lita Chantler: "It's only after her!" You throw Lita to Umôrdhoth in order to spare your lives. <b>(→R3)</b>  

Rulings (<https://arkhamdb.com/card/01157>):

> - Note that Umôrdhoth doesn't have the ***Monster*** trait, so it will not take increased damage from [Lita Chantler](https://arkhamdb.com/card/01117).
> - Note that the [action]action ability here is not a **Parley**, so you will get hit by an attack of opportunity when using it, and your investigator can be defeated before that action resolves.
> - If an enemy is “considered” engaged with you because of the Massive keyword, it will enable abilities – like the [Machete](https://arkhamdb.com/card/01020)’s – that require you to be engaged with an enemy. However, there is no timing point of engagement, you’re just “considered” engaged with it, so you can’t really trigger reactions to becoming engaged with the enemy, like [Zoey Samaras](https://arkhamdb.com/card/02001) or [Zoey's Cross](https://arkhamdb.com/card/02006).

- **Today:** the [action] is writable: a native condition for Lita and `ReachResolution`; it provokes, as the ruling wants. **Missing:** *Massive*; *a health modifier that defeat reads*, scaled by investigators; *ready an enemy*.
- **Corpus:** Massive is dropped (ingestion note); the "+4 health" is in no note; `is_unique`, `subname` dropped.
- **Issue:** #652 (Massive), #1087 (engagement after readying); the health and the ready: none.

### 01158 Umôrdhoth's Wrath

*Curse.*

> <b>Revelation</b> - Test [willpower] (5). For each point you fail by, you must either (choose one): Choose and discard a card from your hand, or take 1 damage and 1 horror.  

- **Today:** the test and one choice are writable. **Missing:** *repeat a choice for each point failed by*. With difficulty 5 it can be unrolled into five conditional choices.
- **Issue:** none.

## The four Agents sets (one is in each game of The Devourer Below)

### 01175 Screeching Byakhee

*Monster. Byakhee.*

> <b>Prey</b> - Lowest remaining sanity.  
> Hunter.  
> While engaged with an investigator with remaining sanity 4 or fewer, Screeching Byakhee gets +1 fight and +1 evade.  

- **Today:** Hunter works. **Missing:** *prey by remaining sanity*; *a conditional modifier on itself* (+1 fight, +1 evade).
- **Corpus:** prey is `Default`.
- **Issue:** #1131 (prey), #679 (conditional modifier).

### 01176 The Yellow Sign

*Omen.*

> <b>Revelation</b> - Test [willpower] (4). If you fail, take 2 horror and search your deck for a [[Madness]] weakness. Draw that card and shuffle your deck.  

Rulings (<https://arkhamdb.com/card/01176>):

> - If you fail the test and draw [Psychosis](https://arkhamdb.com/card/01099), its **Forced** ability will immediately trigger and deal 1 direct damage to you.
> - If you already have [Hypochondria](https://arkhamdb.com/card/01100) out, that's insta-death, congratulations :) [auto_fail]

- **Today:** writable: a test, 2 horror, and `SearchDeck` for a Madness weakness.
- **Issue:** none needed.

### 01177 Yithian Observer

*Monster. Yithian.*

> <b>Prey</b> - Fewest cards in hand.  
> <b>Forced</b> - When Yithian Observer attacks you: Discard 1 card at random from your hand. If you cannot, Yithian Observer deals +1 damage and +1 horror for this attack.  

Rulings (<https://arkhamdb.com/card/01177>):

> - If you play a card while engaged with Yithian Observer, it will make an attack of opportunity against you and resolve its **Forced** ability, after you pay the cost of the card but before you resolve its effects or put it into play. If the ability makes you discard that card at random, you’ll end up having wasted resources without gaining anything in return.
> - If you play [Dodge](https://arkhamdb.com/card/01023) or [Hypnotic Gaze](https://arkhamdb.com/card/02153) on [Yithian Observer](https://arkhamdb.com/card/01177)'s attack, it interrupts the initiation of the **Forced** effect and neither attack nor forced effect triggers.

- **Today:** the random discard is writable. **Missing:** *prey by cards in hand*; *modify the attack in progress* (+1 damage and +1 horror); the Dodge order, as 01137. The first ruling also makes the order of play and attack of opportunity visible: the played card must still be in hand when the attack resolves.
- **Corpus:** prey is `Default`.
- **Issue:** #1131, #649; the attack modifier and the Dodge order: none.

### 01178 Offer of Power

*Pact.*

> Peril.  
> <b>Revelation</b> - You must either (choose one): draw 2 cards and place 2 doom on the current agenda (this effect can cause the current agenda to advance), or take 2 horror.  

- **Today:** both options are writable; `Effect::PlaceDoomOnCurrentAgenda` already advances. **Missing:** *peril*.
- **Corpus:** Peril is dropped.
- **Issue:** #138, #139.

### 01179 Relentless Dark Young

*Monster. Dark Young.*

> <b>Prey</b> - Lowest [agility].  
> <b>Forced</b> - At the end of the round: Heal 2 damage from Relentless Dark Young.  

- **Today:** the round-end timing is expressible. **Missing:** *heal an enemy*; its prey is representable (`card_data.rs:265`), but the parser only reads *Highest* skills (`clauses.rs:244`).
- **Corpus:** prey is `Default`.
- **Issue:** #1131; healing: none.

### 01180 Goat Spawn

*Humanoid. Monster.*

> Hunter. Retaliate.  
> <b>Forced</b> - When Goat Spawn is defeated: Each investigator at this location takes 1 horror.  

- **Today:** Hunter and Retaliate work. **Missing:** *an enemy hears its own defeat, in the `when` cell*. `EnemyDefeated` is emitted after the enemy has left play (`combat.rs:182`), and a `when` ability on it is refused (`emit.rs:591`).
- **Issue:** none (ADR 0008 describes the migration).

### 01181 Young Deep One

*Humanoid. Monster. Deep One.*

> <b>Prey</b> - Lowest [combat].  
> Hunter.  
> <b>Forced</b> - After Young Deep One engages you: Take 1 horror.  

- **Today:** Hunter works. **Missing:** *an engagement timing point*.
- **Corpus:** prey is `Default`; the same parser gap as 01179.
- **Issue:** #1131; engagement timing: none (#1087 reworks the same code).

### 01182 Dreams of R'lyeh

*Omen.*

> <b>Revelation</b> - Put Dreams of R'lyeh into play in your threat area.  
> You get -1 [willpower] and -1 sanity.  
> [action]: Test [willpower] (3). If you succeed, Discard Dreams of R'lyeh.  

- **Today:** the -1 [willpower] and the [action] are writable. **Missing:** *a sanity modifier that defeat reads* (`harm.rs:308` compares with the printed sanity).
- **Issue:** none.
