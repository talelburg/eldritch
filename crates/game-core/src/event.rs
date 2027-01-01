//! Events: state-change records emitted as actions resolve.
//!
//! When the engine applies an [`Action`], it produces a sequence of
//! [`Event`] values describing what changed. Events flow back to clients
//! over the websocket (clients update their local view by replaying
//! them) and are the substrate that triggered card abilities listen to.
//!
//! Events are NOT the source of truth for state — that's the action log.
//! Events are derived from action application and are useful as a
//! denormalized "what happened" stream.
//!
//! [`Action`]: crate::action::Action

use card_dsl::card_data::{CardCode, CardType};
use card_dsl::dsl::{Determination, HarmKind};
use serde::{Deserialize, Serialize};

use crate::scenario::ScenarioEnding;
use crate::state::{
    AbilityAddress, AbilitySource, CampaignNote, CardInstanceId, ChaosToken, DiscardPile,
    EliminationCause, EnemyId, InvestigatorFate, InvestigatorId, LocationId, Phase, SkillKind,
    TokenResolution, UseKind, Zone,
};

/// What an [`Event::SkillTestWaiting`]'s test waits for.
///
/// `glossary/Nested_Skill_Tests.md`: *"If the first skill test was part of an
/// action, the second skill test does not initiate until that action has
/// finished resolving."*
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SkillTestWait {
    /// The whole action the first test is part of.
    Action,
    /// The first test alone, which is part of no action.
    Test,
}

/// Which trauma track an [`Event::TraumaSuffered`] applies to.
///
/// The [campaign record](crate::state::GameState::campaign_record) keeps the
/// totals, and [`Event::TraumaPlaced`] is what they do to the next scenario's
/// start (`glossary/Campaign_Play.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TraumaKind {
    /// *"For each physical trauma an investigator has, that investigator begins
    /// each subsequent scenario in the campaign with 1 damage."*
    Physical,
    /// *"For each mental trauma an investigator has, that investigator begins
    /// each subsequent scenario in the campaign with 1 horror."*
    Mental,
}

/// One state-change record emitted by the engine. The [module docs](self) say
/// who reads the stream.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Event {
    /// A scenario session has begun.
    ScenarioStarted,
    /// A new phase began.
    PhaseStarted {
        /// The phase that just started.
        phase: Phase,
    },
    /// A phase ended.
    PhaseEnded {
        /// The phase that just ended.
        phase: Phase,
    },
    /// An investigator's turn ended (Investigation phase).
    TurnEnded {
        /// Whose turn it was.
        investigator: InvestigatorId,
    },
    /// An investigator's count of **standard** actions changed. Additional
    /// actions are not announced: gaining, using or losing one emits nothing,
    /// so a client reads them from state (`engine::actions_available`).
    ActionsRemainingChanged {
        /// Whose action count changed.
        investigator: InvestigatorId,
        /// New standard count (`Investigator::actions_remaining`).
        new_count: u8,
    },
    /// An investigator moved between locations.
    InvestigatorMoved {
        /// Who moved.
        investigator: InvestigatorId,
        /// Origin location.
        from: LocationId,
        /// Destination location.
        to: LocationId,
    },
    /// A chaos token was revealed during a skill test.
    ChaosTokenRevealed {
        /// The token revealed, as drawn from the bag.
        token: ChaosToken,
        /// How the token resolves against the scenario's modifier table:
        /// a numeric modifier, [`AutoFail`], or [`ElderSign`]. When a
        /// [`TreatRevealedToken`](card_dsl::dsl::InvestigatorConstant::TreatRevealedToken)
        /// substitutes it, this is the resolution of the token it counts as
        /// (The Necronomicon 01009: a drawn `ElderSign` resolving as
        /// [`AutoFail`]).
        ///
        /// [`AutoFail`]: TokenResolution::AutoFail
        /// [`ElderSign`]: TokenResolution::ElderSign
        resolution: TokenResolution,
    },
    /// An investigator discovered clues: they took them from a location
    /// (`glossary/Clues.md`).
    CluesDiscovered {
        /// Who discovered the clues.
        investigator: InvestigatorId,
        /// How many.
        count: u8,
    },
    /// An investigator gained clues from the token pool. Not a discovery, so
    /// [`Event::CluesDiscovered`] stays silent.
    CluesGained {
        /// Who gained the clues.
        investigator: InvestigatorId,
        /// How many.
        count: u8,
    },
    /// An investigator's clues were put on a location by a card's effect. Clues
    /// an eliminated investigator leaves behind are not.
    CluesPlaced {
        /// Whose clues they were.
        investigator: InvestigatorId,
        /// Where they went.
        location: LocationId,
        /// How many.
        count: u8,
    },
    /// An investigator spent clues, returning them to the token pool. A group's
    /// spend emits one for each investigator who put any in.
    CluesSpent {
        /// Who spent the clues.
        investigator: InvestigatorId,
        /// How many.
        count: u8,
    },
    /// A location's clue count changed, whatever changed it.
    LocationCluesChanged {
        /// The location.
        location: LocationId,
        /// New clue count.
        new_count: u8,
    },
    /// Damage was placed on the investigator card. Only the share that lands
    /// on the investigator card counts, never the share an asset they control
    /// soaks: see GLOSSARY "Taken by you / placed on your investigator".
    DamagePlacedOnInvestigator {
        /// Whose investigator card the damage was placed on.
        investigator: InvestigatorId,
        /// Amount of damage placed.
        amount: u8,
    },
    /// Horror was placed on the investigator card. Only the share that lands
    /// on the investigator card counts, never the share an asset they control
    /// soaks: see GLOSSARY "Taken by you / placed on your investigator".
    HorrorPlacedOnInvestigator {
        /// Whose investigator card the horror was placed on.
        investigator: InvestigatorId,
        /// Amount of horror placed.
        amount: u8,
    },
    /// An investigator with trauma started the scenario with it on their
    /// investigator card. Appendix III step 2: *"each player places damage
    /// equal to his or her physical trauma, and horror equal to his or her
    /// mental trauma, on his or her investigator card."*
    ///
    /// Deliberately neither [`Event::DamagePlacedOnInvestigator`] nor
    /// [`Event::HorrorPlacedOnInvestigator`]: it is no deal, so no ability
    /// answers to it.
    TraumaPlaced {
        /// Whose investigator card it was placed on.
        investigator: InvestigatorId,
        /// Damage placed, for their physical trauma.
        damage: u8,
        /// Horror placed, for their mental trauma.
        horror: u8,
    },
    /// An investigator suffered trauma, which is now in their entry in the
    /// [campaign record](crate::state::GameState::campaign_record).
    TraumaSuffered {
        /// Who suffered the trauma.
        investigator: InvestigatorId,
        /// Physical or mental.
        kind: TraumaKind,
        /// How many trauma.
        amount: u8,
    },
    /// An investigator was killed or driven insane, which is now in their entry
    /// in the [campaign record](crate::state::GameState::campaign_record). At
    /// most once per investigator. It eliminates nobody from the scenario in
    /// progress.
    InvestigatorFateSet {
        /// Who was killed or driven insane.
        investigator: InvestigatorId,
        /// [`Killed`](InvestigatorFate::Killed) or
        /// [`Insane`](InvestigatorFate::Insane), never
        /// [`Alive`](InvestigatorFate::Alive).
        fate: InvestigatorFate,
    },
    /// An investigator earned experience from the scenario, which is now in
    /// their entry in the
    /// [campaign record](crate::state::GameState::campaign_record). What it was
    /// counted from is in the
    /// [scenario result](crate::state::GameState::scenario_result). Sent once
    /// per investigator at the scenario's end, and not at all for one whose
    /// experience was counted from nothing.
    ExperienceEarned {
        /// Who earned it.
        investigator: InvestigatorId,
        /// How much, all told. 0 when their penalties cancel the rest.
        total: u32,
    },
    /// A note was recorded in the campaign log.
    CampaignNoteRecorded {
        /// The note.
        note: CampaignNote,
    },
    /// A recorded note was crossed out of the campaign log.
    CampaignNoteCrossedOut {
        /// The note.
        note: CampaignNote,
    },
    /// An investigator gained resources.
    ResourcesGained {
        /// Who received resources.
        investigator: InvestigatorId,
        /// Amount gained.
        amount: u8,
    },
    /// An investigator paid / lost resources (a `Cost::Resources` payment for an
    /// activated ability, or a card's printed play cost on `PlayCard`).
    ResourcesPaid {
        /// Who paid resources.
        investigator: InvestigatorId,
        /// Amount paid.
        amount: u8,
    },
    /// An investigator discarded resources from their resource pool: Paranoia
    /// 01097's *"Discard all your resources."* Neither a payment nor a move, so
    /// [`Event::ResourcesPaid`] stays silent and a trigger on spending or paying
    /// resources does not see it. A discard from an empty pool emits nothing.
    ResourcesDiscarded {
        /// Whose pool the resources left.
        investigator: InvestigatorId,
        /// How many were discarded.
        amount: u8,
    },
    /// Tokens were spent from a card's runtime uses-pool, to pay a
    /// `Cost::SpendUses` (".38 Special": "Spend 1 ammo") or by an effect that
    /// spends them. Every spend emits it, through the engine's one
    /// uses-spending path (for a native,
    /// [`NativeCx::spend_uses`](crate::engine::NativeCx::spend_uses)). A use
    /// *moved* off a card is not spent: see [`Event::UsesMovedToResourcePool`].
    UsesSpent {
        /// Investigator who spent them: the activator, for a cost.
        investigator: InvestigatorId,
        /// The source asset instance whose uses were spent.
        instance_id: CardInstanceId,
        /// Which uses-kind was spent.
        kind: UseKind,
        /// How many were spent.
        amount: u8,
    },
    /// Uses moved off a card into an investigator's resource pool, each
    /// becoming a resource (Forbidden Knowledge 01058: *"Move 1 secret from
    /// Forbidden Knowledge to your resource pool, as a resource."*), through
    /// [`NativeCx::move_uses_to_resource_pool`](crate::engine::NativeCx::move_uses_to_resource_pool).
    ///
    /// Deliberately neither [`Event::ResourcesGained`] nor
    /// [`Event::UsesSpent`]. The card's ruling
    /// (<https://arkhamdb.com/card/01058>): *"Moving secrets from Forbidden
    /// Knowledge to your resource pool **does not** count as 'gaining'
    /// resources"*; and spending uses is a cost (`glossary/Uses.md`), which a
    /// move by an effect is not. Anything keyed on gaining or on spending must
    /// not see it.
    UsesMovedToResourcePool {
        /// Whose resource pool received them.
        investigator: InvestigatorId,
        /// The asset instance the uses left.
        instance_id: CardInstanceId,
        /// Which uses-kind moved.
        kind: UseKind,
        /// How many moved: no more than the card had.
        amount: u8,
    },
    /// Resources moved out of an investigator's resource pool onto a card
    /// (Hospital Debts 01011: *"Move 1 resource from your resource pool to
    /// Hospital Debts."*), through
    /// [`NativeCx::move_resources_to_card`](crate::engine::NativeCx::move_resources_to_card).
    ///
    /// Deliberately neither [`Event::ResourcesPaid`] nor a gain: the move is
    /// the ability's effect, not its cost, and the official FAQ (Stylish Coat)
    /// sets a move of resources apart from gaining them. The count lands on
    /// [`CardInPlay::resources`](crate::state::CardInPlay::resources).
    ResourcesMovedToCard {
        /// Whose resource pool they left.
        investigator: InvestigatorId,
        /// The card instance they now sit on.
        instance_id: CardInstanceId,
        /// How many moved: no more than the pool held.
        amount: u8,
    },
    /// Horror moved from one card to another (The Necronomicon 01009:
    /// *"Move 1 horror from The Necronomicon to Daisy Walker."*), through
    /// [`NativeCx::move_horror`](crate::engine::NativeCx::move_horror).
    ///
    /// Deliberately neither [`Event::HorrorPlacedOnInvestigator`] nor a
    /// [`TimingEvent::DamagePlaced`](crate::engine::TimingEvent::DamagePlaced)
    /// window: the 01009 ruling (<https://arkhamdb.com/card/01009>) reads
    /// *"Moving damage or horror is different from 'dealing' or 'taking'
    /// damage or horror, so does not trigger effects"*, and the official FAQ
    /// adds *"Moving tokens does not count as healing for the purpose of card
    /// effects."* Nothing keyed on harm or on healing sees it (ADR 0009).
    HorrorMoved {
        /// The card instance the horror left.
        from: CardInstanceId,
        /// The card instance it now sits on: an investigator card or an
        /// asset with a sanity value.
        to: CardInstanceId,
        /// How many moved: no more than `from` held.
        amount: u8,
    },
    /// A skill test was declared and resolution has begun.
    SkillTestStarted {
        /// Investigator taking the test.
        investigator: InvestigatorId,
        /// Skill the test is against.
        skill: SkillKind,
        /// Difficulty: total to meet or exceed for success.
        difficulty: i8,
    },
    /// A skill test would have started inside another, so it waits:
    /// `glossary/Nested_Skill_Tests.md`, *"instead the second skill test does
    /// not initiate until the first skill test has finished resolving."* Its
    /// own [`SkillTestStarted`](Self::SkillTestStarted) follows when it starts,
    /// if it does.
    SkillTestWaiting {
        /// Investigator who will take the test.
        investigator: InvestigatorId,
        /// The printed code of the card the test is named after. `None` for a
        /// test named after no card.
        code: Option<CardCode>,
        /// What it waits for.
        until: SkillTestWait,
    },
    /// A skill test's [`Determination`] was latched by a card effect: the
    /// test now automatically fails, or automatically succeeds, whatever
    /// the numbers say.
    ///
    /// **Narrative, not adjudication.** The determination itself lives in
    /// the recorded-modifier population and is read through the test-level
    /// query (ADR 0007); nothing in the engine branches on this event. It
    /// exists because the event log is the client's only narrative channel,
    /// and the outcome event's reason says that a test was decided
    /// automatically, not which card decided it.
    ///
    /// Not emitted for the determination an `[auto_fail]` chaos token
    /// latches: that cause is already on the log as the
    /// [`ChaosTokenRevealed`](Self::ChaosTokenRevealed) carrying
    /// [`TokenResolution::AutoFail`], and a second event for the same
    /// moment would read as two determinations.
    SkillTestDeterminationLatched {
        /// The investigator taking the determined test.
        investigator: InvestigatorId,
        /// Which determination was latched.
        determination: Determination,
        /// The in-play card instance whose ability latched it, when there
        /// is one. `None` for an effect with no in-play source — an event
        /// card resolving out of hand, or a committed card's effect —
        /// mirroring the recorded row's own
        /// [`source`](crate::state::RecordedModifier::source). Widening
        /// that attribution is the row's problem, not this event's.
        source: Option<CardInstanceId>,
    },
    /// A skill test succeeded: the investigator's total met or exceeded the
    /// difficulty, or the test was determined to succeed automatically.
    ///
    /// `total`, `difficulty` and `margin` are the RR ST.6 comparison's own
    /// numbers.
    SkillTestSucceeded {
        /// Investigator who passed the test.
        investigator: InvestigatorId,
        /// Skill the test was against.
        skill: SkillKind,
        /// Why the test succeeded.
        reason: SuccessReason,
        /// The ST.5 modified skill value.
        total: i8,
        /// The difficulty `total` was compared against at ST.6: 0 on an
        /// automatic success. Not necessarily the one
        /// [`SkillTestStarted`](Event::SkillTestStarted) announced.
        difficulty: i8,
        /// `total - difficulty`. Always `>= 0` for a success.
        margin: i8,
    },
    /// A skill test failed. Either the total fell short of the
    /// difficulty, or the test was determined to fail automatically.
    ///
    /// `total`, `difficulty` and `by` are the RR ST.6 comparison's own
    /// numbers.
    SkillTestFailed {
        /// Investigator who failed the test.
        investigator: InvestigatorId,
        /// Skill the test was against.
        skill: SkillKind,
        /// Why the test failed.
        reason: FailureReason,
        /// The ST.5 modified skill value: never below 0, and 0 on an
        /// automatic failure regardless of skill or modifier.
        total: i8,
        /// The difficulty `total` was compared against at ST.6. Not
        /// necessarily the one [`SkillTestStarted`](Event::SkillTestStarted)
        /// announced.
        difficulty: i8,
        /// Amount the test failed by (`difficulty - total`, always `>= 0`).
        by: i8,
    },
    /// The skill-test resolution sequence finished. Cleanup events
    /// (committed-card discards, etc.) precede this; downstream
    /// listeners use it as a "test is fully over" signal.
    SkillTestEnded {
        /// Investigator the test was for.
        investigator: InvestigatorId,
    },
    /// An enemy entered play at a location: drawn (from the encounter deck,
    /// or as a weakness from its bearer's deck), or put into play by an
    /// effect.
    ///
    /// Emitted by the spawn path (in `engine::dispatch`) when the enemy
    /// lands in [`GameState::enemies`](crate::state::GameState::enemies).
    /// `engaged_with` is `Some(investigator)` when the spawn engaged
    /// someone: the drawer of an enemy with no Spawn instruction, the prey of
    /// one that spawns *"Engaged with Prey"*, or the investigator its prey
    /// picked at its location (`glossary/Enemy_Engagement.md`). It is `None`
    /// when no investigator was there to engage, or when a prey tie there
    /// waits on a pick
    /// ([`EngagementTieFrame`](crate::state::EngagementTieFrame)).
    ///
    /// When `engaged_with == Some(_)`, the spawn handler also emits
    /// [`EnemyEngaged`](Self::EnemyEngaged) immediately after this
    /// event, so listeners that key off engagement transitions see
    /// the on-spawn engagement uniformly with mid-game engagements.
    EnemySpawned {
        /// The newly-spawned enemy's stable id (freshly minted from
        /// [`GameState::enemy_ids`](crate::state::GameState::enemy_ids)).
        enemy: EnemyId,
        /// Printed code of the spawned enemy.
        code: CardCode,
        /// Where the enemy spawned on the location map.
        location: LocationId,
        /// If the spawn engaged an investigator on arrival, who. `None` if
        /// it engaged no one, or not yet.
        engaged_with: Option<InvestigatorId>,
    },
    /// An enemy became engaged with an investigator.
    ///
    /// An enemy taken from another investigator (the Engage action) logs
    /// that investigator's [`EnemyDisengaged`](Self::EnemyDisengaged)
    /// immediately before this event.
    EnemyEngaged {
        /// The engaged enemy.
        enemy: EnemyId,
        /// The investigator the enemy is now engaged with.
        investigator: InvestigatorId,
    },
    /// A hunter enemy moved one location during Enemy-phase step 3.2
    /// (Rules Reference p.12). Engagement on arrival, if any, emits a
    /// paired [`EnemyEngaged`](Self::EnemyEngaged) immediately after.
    EnemyMoved {
        /// The enemy that moved.
        enemy: EnemyId,
        /// Destination location.
        to: LocationId,
    },
    /// An investigator evaded an enemy — by an Evade action, a designated
    /// **Evade**, or an automatic evade. Logged as the evasion resolves,
    /// before the [`EnemyDisengaged`](Self::EnemyDisengaged) and
    /// [`EnemyExhausted`](Self::EnemyExhausted) it brings about.
    EnemyEvaded {
        /// The evaded enemy.
        enemy: EnemyId,
        /// The investigator who evaded it.
        investigator: InvestigatorId,
    },
    /// An enemy disengaged from an investigator (e.g. via a
    /// successful Evade).
    EnemyDisengaged {
        /// The enemy that disengaged.
        enemy: EnemyId,
        /// The investigator it was previously engaged with.
        investigator: InvestigatorId,
    },
    /// An enemy was exhausted (e.g. via a successful Evade or after
    /// attacking).
    EnemyExhausted {
        /// The enemy that exhausted.
        enemy: EnemyId,
    },
    /// An enemy was readied (e.g. during the Upkeep phase).
    EnemyReadied {
        /// The enemy that readied.
        enemy: EnemyId,
    },
    /// An enemy took damage.
    EnemyDamaged {
        /// The damaged enemy.
        enemy: EnemyId,
        /// Amount of damage applied.
        amount: u8,
        /// The enemy's new accumulated damage after the application.
        new_damage: u8,
    },
    /// Damage was healed from an enemy. Emitted only when some was. The inverse
    /// of [`EnemyDamaged`](Self::EnemyDamaged).
    EnemyHealed {
        /// The healed enemy.
        enemy: EnemyId,
        /// How much was actually healed (≤ the amount the card says).
        amount: u8,
        /// The damage left on the enemy.
        new_damage: u8,
    },
    /// An enemy was defeated (damage reached `max_health` or a card
    /// effect explicitly defeated it). The enemy is removed from
    /// `GameState::enemies` after this event fires.
    ///
    /// Defeat takes the enemy out of *play*, but not out of the *game*:
    /// its card is placed in the pile `glossary/Defeat.md` names — *"the
    /// encounter discard pile (or on its owner's discard pile if it is a
    /// weakness)"*, or the victory display instead for a Victory enemy. The
    /// event that says where follows this one:
    /// [`CardDiscarded`](Self::CardDiscarded),
    /// [`EnteredVictoryDisplay`](Self::EnteredVictoryDisplay), or
    /// [`CardRemovedFromGame`](Self::CardRemovedFromGame) when it has no pile to
    /// go to, as when its owner is eliminated.
    ///
    /// Defeat does NOT emit a paired [`EnemyDisengaged`] for an enemy
    /// that was engaged at the time of defeat. Engagement implicitly
    /// terminates because the enemy has left play. Consumers tracking
    /// engagement via the event stream should treat `EnemyDefeated` as
    /// terminating any engagement the enemy had.
    ///
    /// [`EnemyDisengaged`]: Event::EnemyDisengaged
    EnemyDefeated {
        /// The defeated enemy.
        enemy: EnemyId,
        /// Who defeated it, if attributable. `None` for non-
        /// investigator-attributed defeats (e.g. effects that just
        /// say "defeat this enemy").
        by: Option<InvestigatorId>,
    },
    /// An investigator was eliminated from the scenario. The investigator's
    /// [`Status`](crate::state::Status) has been flipped from `Active` to
    /// `Defeated` / `Resigned`. The investigator entry
    /// stays in `state.investigators` so consumers can still identify them by
    /// id; they just can't take actions or be targeted as "active."
    ///
    /// **Elimination, not defeat** — `glossary/Elimination.md` opens *"A player
    /// is eliminated from a scenario any time his or her investigator is
    /// defeated, or if he or she resigns"*, and `glossary/Resign.md` is
    /// explicit that an investigator who resigns *"is not considered to have
    /// been defeated"*. Defeat is one [`EliminationCause`] among five, so the
    /// umbrella term is the one the event carries.
    InvestigatorEliminated {
        /// The eliminated investigator.
        investigator: InvestigatorId,
        /// What eliminated them.
        cause: EliminationCause,
    },
    /// An investigator's player deck was shuffled. State inspection
    /// has the new order; this event is the announcement.
    DeckShuffled {
        /// Whose deck was shuffled.
        investigator: InvestigatorId,
    },
    /// A card was found by a deck search and moved to an investigator's hand
    /// ([`Effect::SearchDeck`](card_dsl::dsl::Effect::SearchDeck): Old Book of
    /// Lore 01031, Research Librarian 01032). Distinct from
    /// [`CardsDrawn`](Self::CardsDrawn) — a search is not a "draw" (no on-draw
    /// triggers key off it), and it names the specific card.
    CardSearchedToHand {
        /// The investigator who searched and now holds the card.
        investigator: InvestigatorId,
        /// The card moved to hand.
        code: CardCode,
    },
    /// A card committed to a skill test went back to its investigator's hand
    /// at RR ST.8, instead of being discarded: Opportunist 01053's *"If you
    /// succeed by 3 or more, return Opportunist to your hand after this test
    /// instead of discarding it."* Emitted in place of the
    /// [`CardDiscarded`](Self::CardDiscarded) the card would otherwise get,
    /// before [`SkillTestEnded`](Self::SkillTestEnded).
    CommittedCardReturnedToHand {
        /// Whose hand the card returned to.
        investigator: InvestigatorId,
        /// The card returned to hand.
        code: CardCode,
    },
    /// An event went to the bottom of its owner's deck instead of their
    /// discard pile, after they played it or as it was discarded from play:
    /// Wendy's Amulet 01014's *"Place it on the bottom of your deck instead of
    /// in your discard pile."* Emitted in place of the
    /// [`CardDiscarded`](Self::CardDiscarded) the event would otherwise get.
    /// Into an empty deck the event becomes the deck. It names no source zone:
    /// the line before it, the play or the leave-play context, says where the
    /// card came from.
    CardPlacedOnBottomOfDeck {
        /// Whose deck the card went to: its owner's.
        investigator: InvestigatorId,
        /// The event placed.
        code: CardCode,
    },
    /// A card moved from an investigator's discard pile to their hand:
    /// Scavenging 01073's *"Choose an \[\[Item\]\] card in your discard pile and
    /// add it to your hand."* Not a draw, so no on-draw trigger keys off it.
    CardAddedToHandFromDiscard {
        /// Whose discard pile the card left, and whose hand it joined.
        investigator: InvestigatorId,
        /// The card moved.
        code: CardCode,
    },
    /// An investigator's whole discard pile was removed from the game, into
    /// their own removed-from-game pile: Abandoned and Alone 01015's *"remove
    /// all cards in your discard pile from the game."* One event for the pile,
    /// not a [`CardRemovedFromGame`](Self::CardRemovedFromGame) per card. An
    /// empty pile emits nothing.
    DiscardPileRemovedFromGame {
        /// Whose discard pile it was, and whose removed-from-game pile the
        /// cards joined: a discard pile holds only its investigator's cards.
        investigator: InvestigatorId,
        /// The cards removed, in pile order (bottom first).
        cards: Vec<CardCode>,
    },
    /// A shuffle of the shared encounter deck occurred. Emitted by
    /// `shuffle_encounter_deck` (in `engine::dispatch`) iff the deck
    /// had ≥ 2 cards (a 0- or 1-card shuffle is a no-op and emits
    /// nothing). Has no payload — the encounter deck is shared, so
    /// no investigator ID is needed.
    EncounterDeckShuffled,
    /// An investigator drew `count` cards from their player deck. The
    /// cards have already been moved from deck to hand by the time
    /// this event fires; the specific card codes are not in the event
    /// payload (state inspection has the post-draw hand). Cards are
    /// drawn from the deck front, i.e. top.
    CardsDrawn {
        /// The investigator who drew.
        investigator: InvestigatorId,
        /// How many cards were drawn.
        count: u8,
    },
    /// An investigator completed a mulligan. `redrawn_count` is the
    /// number of cards swapped (0 if the player kept their hand).
    /// State inspection has the new hand contents.
    MulliganPerformed {
        /// Who mulliganed.
        investigator: InvestigatorId,
        /// How many cards were redrawn.
        redrawn_count: u8,
    },
    /// A weakness card was set aside from an investigator's opening hand
    /// during scenario setup (Rules Reference step 8: "Each weakness card
    /// drawn during this step is ignored, set aside (without resolving
    /// it), and replaced by drawing another card from the deck.").
    ///
    /// Emitted by `replace_opening_hand_weaknesses` (in
    /// `engine::dispatch::cards`) for each weakness pulled from the hand
    /// before drawing a replacement. The weakness moves to
    /// `investigator.setaside`; once the mulligan loop drains it is
    /// shuffled back into the owner's deck.
    WeaknessSetAside {
        /// The investigator whose opening hand contained the weakness.
        investigator: InvestigatorId,
        /// The weakness card code that was set aside.
        code: CardCode,
    },
    /// Every investigator in `state.investigators` is now non-Active.
    /// Fires immediately after the [`InvestigatorEliminated`] that
    /// flipped the last active investigator.
    ///
    /// **Elimination, not defeat.** The predicate is the one
    /// `glossary/Elimination.md` step 6 asks — *"If there are no remaining
    /// players, the scenario ends."* — so this fires just as well for a
    /// scenario nobody was defeated in, every investigator having walked out
    /// through a Resign ability (`glossary/Resign.md`: an investigator who
    /// resigns *"is not considered to have been defeated"*). The
    /// scenario's no-resolution ending comes with it, unless an enemy's defeat is
    /// pending: then the ending waits for that defeat, whose objective may reach a
    /// resolution point instead. Nothing reads the event itself.
    ///
    /// [`InvestigatorEliminated`]: Event::InvestigatorEliminated
    AllInvestigatorsEliminated,
    /// An investigator began playing a card: Rules Reference Appendix I step 3,
    /// *"The card commences being played"*, from hand or, under a permission
    /// such as Wendy's Amulet 01014, from their discard pile. Fires as the card
    /// leaves that zone, before any `Trigger::OnPlay` effects resolve (the play
    /// *causes* the effects) and before the card lands in its destination zone.
    ///
    /// Not the play's completion. Step 4, where *"The card is regarded as
    /// played"*, is the `CardPlayed` triggering condition, which "after you
    /// play" reactions listen to (Heirloom of Hyperborea 01012).
    PlayCommenced {
        /// Who played the card.
        investigator: InvestigatorId,
        /// The card code that was played.
        code: CardCode,
    },
    /// An encounter card entered an investigator's threat area
    /// (persistent treachery / weakness). Mirror of the in-play entry
    /// path for player cards; the discard mirror reuses
    /// [`CardDiscarded`](Event::CardDiscarded) with
    /// `from: Zone::ThreatArea`.
    CardEnteredThreatArea {
        /// The investigator whose threat area the card entered.
        investigator: InvestigatorId,
        /// The card code that entered.
        code: CardCode,
        /// The minted in-play instance id.
        instance_id: CardInstanceId,
    },
    /// An encounter card was attached to a location (Obscuring Fog
    /// 01168's Revelation). The location-attachment mirror of
    /// [`CardEnteredThreatArea`](Event::CardEnteredThreatArea); the
    /// discard mirror reuses [`CardDiscarded`](Event::CardDiscarded) with
    /// `from: Zone::LocationAttachment`.
    CardAttachedToLocation {
        /// The location the card attached to.
        location: LocationId,
        /// The card code that attached.
        code: CardCode,
        /// The minted in-play instance id.
        instance_id: CardInstanceId,
    },
    /// A card was **put into play at** a location, under no
    /// investigator's control — act 01109b's *"Put the set-aside Lita
    /// Chantler into play in the Parlor"*. Distinct from
    /// [`CardAttachedToLocation`](Event::CardAttachedToLocation): the card
    /// lands in the location's `cards_at_location` zone, which carries
    /// neither an attachment's lifetime nor its audience.
    CardPutIntoPlayAtLocation {
        /// The location the card was put into play at.
        location: LocationId,
        /// The card code that entered play.
        code: CardCode,
        /// The minted in-play instance id.
        instance_id: CardInstanceId,
    },
    /// A card was discarded — moved from `from` to the discard pile `to`.
    /// Fires for played events after their on-play effects resolve, for
    /// discards from hand, from play, from a threat area and from a location
    /// attachment, each with the matching `from` zone.
    ///
    /// Names the pile the card **landed in**, not a controller: an encounter
    /// card has no investigator to name, and the pile is what a reader of the
    /// log wants to follow.
    CardDiscarded {
        /// The discarded card code.
        code: CardCode,
        /// Where the card came from before landing in discard.
        from: Zone,
        /// The discard pile the card landed in.
        to: DiscardPile,
    },
    /// A card left play and was **removed from the game** rather than
    /// discarded — `glossary/Removed_from_Game.md`: *"A card that has been removed
    /// from the game is placed away from the game area and has no further
    /// interaction with the game in any manner for the duration of its
    /// removal."*
    ///
    /// The discard mirror of [`CardDiscarded`](Event::CardDiscarded), emitted
    /// once per card by the leave-play exits in
    /// [`board`](crate::engine::board). Three paths reach it:
    ///
    /// - **elimination step 1**, which removes the cards an eliminated
    ///   investigator controls in play and owns in their threat area, each to
    ///   its owner's pile — the investigator's own cards to theirs;
    /// - **a removed location**: Trapped 01108 removes the Study 01111 through
    ///   `remove_location_from_game`;
    /// - **a discarded scenario-owned card**, which has no discard pile to go
    ///   to. Lita Chantler 01117 is the corpus case — *"remove her from the
    ///   game (do not place her into any discard pile)"*
    ///   (<https://arkhamdb.com/card/01117>).
    ///
    /// Names no investigator: the pile follows from the card's owner, and a
    /// removed card need not have had a controller at all.
    CardRemovedFromGame {
        /// The removed card code.
        code: CardCode,
        /// Where the card came from before leaving the game.
        from: Zone,
    },
    /// An investigator **took control** of an in-play card — the Parlor
    /// 01115's Parley moving Lita Chantler 01117 out of the location she was
    /// put into play at and into the parleying investigator's play area.
    ///
    /// `glossary/Ownership_and_Control.md`: *"Some abilities may cause cards to
    /// change control during a game."* The card's **owner** is untouched, which
    /// is why the event names only the new controller.
    ControlTaken {
        /// The investigator who now controls the card.
        investigator: InvestigatorId,
        /// The card that changed hands.
        code: CardCode,
        /// The instance that moved — the *same* instance, carrying its damage,
        /// horror, uses and usage counters with it.
        instance_id: CardInstanceId,
    },
    /// `amount` of `kind` (damage or horror) was healed from `investigator`
    /// (First Aid 01019, Medical Texts 01035). The inverse of the damage/horror
    /// events; emitted only when something was actually healed.
    Healed {
        /// The investigator healed.
        investigator: InvestigatorId,
        /// Which track was healed.
        kind: HarmKind,
        /// How much was actually healed (≤ the amount requested).
        amount: u8,
    },
    /// An in-play card was exhausted (turned 90°). Fires as part of
    /// activation cost payment when a card's
    /// [`Cost::Exhaust`](card_dsl::dsl::Cost::Exhaust) resolves, and
    /// from future ready/exhaust effects.
    CardExhausted {
        /// The card's controller.
        investigator: InvestigatorId,
        /// The exhausted in-play instance.
        instance_id: CardInstanceId,
        /// The card code (for log readability; redundant with state).
        code: CardCode,
    },
    /// An investigator's in-play card was readied (flipped from
    /// exhausted to ready) — e.g. during Upkeep step 4.3. Mirror of
    /// [`Event::CardExhausted`]. Enemies readying emit
    /// [`Event::EnemyReadied`] instead.
    CardReadied {
        /// The card's controller.
        investigator: InvestigatorId,
        /// The readied in-play instance.
        instance_id: CardInstanceId,
        /// The card code (for log readability; redundant with state).
        code: CardCode,
    },
    /// An encounter card was revealed from the encounter deck. Fires
    /// before any [`Trigger::Revelation`](card_dsl::dsl::Trigger::Revelation)
    /// effects on the card resolve — the card has been drawn off the
    /// deck and identified, but its Revelation effect has not yet
    /// applied.
    ///
    /// A weakness from a player deck emits it too, when it starts to resolve:
    /// of several drawn together, each at its own turn.
    CardRevealed {
        /// The investigator whose draw produced this reveal. For
        /// Mythos draws, this is the investigator drawing; for forced
        /// reveals (scenario effects), the
        /// scenario module names the controller.
        investigator: InvestigatorId,
        /// The revealed card's code.
        code: CardCode,
        /// The card's type, as resolved by the card registry at reveal
        /// time. Redundant with the metadata lookup but baked into the
        /// event so consumers don't need the registry to filter.
        card_type: CardType,
    },
    /// An activated ability resolved its costs and is about to apply
    /// its effect. Fires after every cost-payment event and before
    /// the ability's own effect events. Downstream reactions that
    /// key on "after an ability is activated" use this as their
    /// trigger point.
    AbilityActivated {
        /// Who activated the ability.
        investigator: InvestigatorId,
        /// What carried the ability — a card instance in play, a location, or
        /// an enemy. Not every source has a
        /// [`CardInstanceId`]; a consumer that
        /// needs one reads
        /// [`AbilitySource::instance`](crate::state::AbilitySource::instance).
        source: AbilitySource,
        /// The code of the card the ability is printed on.
        code: CardCode,
        /// Which ability fired, named by where it is printed.
        address: AbilityAddress,
    },
    /// A scenario ended — at a resolution point, or at none. Emitted as the
    /// scenario's resolution is about to run, not when the ending latches. A
    /// dispatch site latches at a discrete trigger (act/agenda resolution point,
    /// or last-investigator elimination), which arms a
    /// [`ScenarioEnd`](crate::state::Continuation::ScenarioEnd) frame; the
    /// engine then cancels the opportunities and framework steps still on the
    /// continuation stack, runs the game-end Forced abilities (such as Cover Up
    /// 01007's mental trauma), and only then pushes this event. So it can land on a
    /// *later* apply than the latch — the interactive acknowledge of a game-end
    /// forced ability spans an apply boundary.
    ///
    /// Followed by the victory-point locations'
    /// [`EnteredVictoryDisplay`](Self::EnteredVictoryDisplay) events, then those
    /// of the scenario's resolution, and last each investigator's
    /// [`ExperienceEarned`](Self::ExperienceEarned). The resolution can pause for
    /// a player, so the game may still be waiting for input when this event is
    /// sent.
    ///
    /// Fire-once: the latch is first-writer-wins and pushes the `ScenarioEnd`
    /// frame with it, whose steps each run once.
    ScenarioResolved {
        /// How the scenario ended. Carries no win/loss verdict: that is a
        /// standalone-mode projection for the client to compute, not
        /// engine state.
        ending: ScenarioEnding,
    },
    /// A card was placed in the victory display
    /// (`glossary/Victory_Display_Victory_Points.md`): a defeated Victory enemy,
    /// an enemy a card adds there undefeated (Victoria Devereux 01140), or a
    /// victory-point location at scenario resolution. Only the first follows an
    /// [`EnemyDefeated`](Self::EnemyDefeated).
    EnteredVictoryDisplay {
        /// The placed card's printed code.
        code: CardCode,
        /// Its printed Victory value, or 0 if it has none.
        victory: u8,
    },

    /// Doom was placed on a card: by step 1.2 of the Mythos phase or by a
    /// card's effect, which may be placing it on another card.
    ///
    /// **No timing point.** No Core or Dunwich card answers doom being placed.
    /// Zero doom, and doom for a card that isn't in play, emit nothing. Doom
    /// *leaving* has no event of its own: [`AgendaAdvanced`](Self::AgendaAdvanced),
    /// or the event for the card leaving play, says it.
    DoomPlaced {
        /// The card the doom is on.
        on: AbilitySource,
        /// How much was placed, never 0.
        amount: u8,
    },

    /// The agenda at `from` is advancing, terminal or not. All doom in play is
    /// removed after this, before its reverse resolves.
    AgendaAdvanced {
        /// The `agenda_index` of the advancing agenda.
        from: usize,
    },
    /// The act deck advanced: the investigators spent the act at `from`'s
    /// clue threshold and the next act became current. Not emitted when
    /// a *terminal* act is reached — that fires [`ScenarioResolved`].
    ///
    /// [`ScenarioResolved`]: Self::ScenarioResolved
    ActAdvanced {
        /// The `act_index` of the act that advanced (before the cursor
        /// moved).
        from: usize,
    },
    /// An option the engine had already offered in an open reaction window was
    /// withdrawn: a sibling candidate resolved first and left it unable to
    /// initiate (Rules Reference, Triggered Abilities — *"A triggered ability
    /// can only be initiated if its effect has the potential to change the game
    /// state, and its cost (if any) has the potential to be paid in full, taking
    /// active cost modifiers into account."*). Emitted once per withdrawn
    /// option, immediately before the window re-prompts without it.
    ///
    /// Purely explanatory: the withdrawal itself is visible as a shorter option
    /// list, and this event is what lets a client say *why* the option went away
    /// rather than having it silently vanish.
    ReactionOptionLapsed {
        /// The withdrawn option's controller — who was being offered it.
        investigator: InvestigatorId,
        /// The withdrawn option's card code.
        code: CardCode,
        /// Best-effort attribution of what stopped it from initiating.
        reason: LapseReason,
    },
    /// A location was revealed (turned face-up) on first investigator
    /// entry; `clues` were placed on it.
    LocationRevealed {
        /// The revealed location.
        location: LocationId,
        /// Clues placed at reveal, from the location's clue value. These
        /// are *added* to any clues already on the location, so this is
        /// not necessarily the location's resulting clue count.
        clues: u8,
    },
}

/// Why a skill test succeeded.
///
/// Names the cause on the [`SkillTestSucceeded`](Event::SkillTestSucceeded)
/// event for **display attribution** rather than adjudication, as
/// [`FailureReason`] does for a failure: nothing in the engine branches on it
/// (ADR 0007).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SuccessReason {
    /// The investigator's total met or exceeded the difficulty.
    Total,
    /// The test carried a [`Determination::AutomaticSuccess`], so its
    /// difficulty was considered 0.
    AutoSuccess,
}

/// Why a skill test failed.
///
/// Both variants produce a `by` margin on the bracketing
/// [`SkillTestFailed`](Event::SkillTestFailed) event; this enum names
/// the *cause*, for **display attribution** rather than adjudication. No
/// Core + Dunwich card keys off a failure being automatic rather than
/// ordinary, and nothing in the engine branches on it (ADR 0007).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailureReason {
    /// The investigator's clamped total fell short of the difficulty.
    Total,
    /// The test carried a [`Determination::AutomaticFailure`], so the
    /// investigator's total skill value was considered 0 whatever their
    /// skills and modifiers said.
    ///
    /// Deliberately says nothing about *what* determined it: an
    /// `[auto_fail]` chaos token is one source, but a card latching an
    /// [`Effect::AutoResolve`](card_dsl::dsl::Effect::AutoResolve) produces the
    /// same reason with no token drawn at all.
    AutoFail,
}

/// Why an already-offered reaction option could no longer be initiated
/// ([`Event::ReactionOptionLapsed`]).
///
/// **Attribution, not adjudication.** The decision to withdraw the option is
/// made by re-running the reaction scan and seeing that it no longer produces
/// the candidate. The label is then read from the initiation gate's refusal
/// for that candidate alone (ADR 0017), so it names the check that failed
/// rather than guessing at one. A candidate the gate still passes fell out of
/// the scan's own scoping instead ([`OutOfScope`](Self::OutOfScope)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LapseReason {
    /// The card is no longer where the scan found it — played out of hand by a
    /// sibling option, discarded, left play, or (for an act/agenda reaction) no
    /// longer the current act/agenda. Also the label when the card is still
    /// there but the ability is not: its side turned over, or the grant it held
    /// has lapsed.
    SourceGone,
    /// The play cost can no longer be paid in full (Rules Reference p.22): a
    /// sibling option spent the resources. The wallet is shared, so two copies
    /// of a 1-cost Fast event are both offered on 1 resource and only the first
    /// can be played.
    CostUnpayable,
    /// The effect no longer has the potential to change the game state (Rules
    /// Reference, Triggered Abilities) — a sibling option consumed what it would
    /// have acted on, e.g. took the location's last clue before a second
    /// "discover 1 clue at your location" could resolve.
    NoStateChange,
    /// The triggering condition the window belongs to was **prevented** from
    /// resolving by a sibling `when`-cell ability, so the rest of its sequence
    /// is suppressed (Dodge 01023's ruling, quoted on the flag,
    /// [`EmitEventFrame::prevented`](crate::state::EmitEventFrame::prevented)). Unlike the
    /// other reasons, this candidate is not withdrawn by a re-scan — it is
    /// still perfectly initiable; the condition it references is simply no
    /// longer happening.
    ConditionPrevented,
    /// The ability's eligibility condition no longer holds — the condition a
    /// card prints beside an effect the engine cannot introspect (Cover Up
    /// 01007's *"if there are any clues on Cover Up"*).
    NoLongerEligible,
    /// The ability has been initiated as many times as its printed limit allows
    /// this period (`glossary/Limits_and_Maximums.md`) — Roland Banks 01001's
    /// *"(Limit once per round.)"* used up in the meantime.
    UsageLimitReached,
    /// The option's controller is no longer an Active investigator: they were
    /// eliminated while the window was open, and an eliminated investigator
    /// initiates nothing (`glossary/Elimination.md`).
    NotActive,
    /// Another investigator is resolving an encounter card with peril, so the
    /// option's controller cannot play cards or trigger abilities
    /// (`glossary/Peril.md`).
    BarredByPeril,
    /// A constant "cannot play" now forbids the controller this card's type —
    /// Dissonant Voices 01165's *"You cannot play assets or events."* arrived
    /// after a Fast event was offered.
    PlayBanned,
    /// The option's card is unique, and a card with its title is now in play
    /// (`glossary/Unique.md`: *"A player cannot bring into play a unique card
    /// if a copy of that card (by title) is already in play."*).
    CopyInPlay,
    /// The option could still be initiated, but no longer belongs to this
    /// window: the scan's own scoping excludes it. A before-attack window
    /// admits only reactors at the attacked investigator's location, so an
    /// investigator who has moved away from it falls out of scope.
    OutOfScope,
}

#[cfg(test)]
mod enemy_spawned_event_tests {
    use super::*;

    #[test]
    fn enemy_spawned_with_engagement_serde_roundtrip() {
        let ev = Event::EnemySpawned {
            enemy: EnemyId(7),
            code: CardCode::new("_synth_enemy"),
            location: LocationId(10),
            engaged_with: Some(InvestigatorId(1)),
        };
        let json = serde_json::to_string(&ev).expect("serialize");
        let back: Event = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, ev);
    }

    #[test]
    fn enemy_spawned_without_engagement_serde_roundtrip() {
        let ev = Event::EnemySpawned {
            enemy: EnemyId(8),
            code: CardCode::new("_synth_enemy"),
            location: LocationId(10),
            engaged_with: None,
        };
        let json = serde_json::to_string(&ev).expect("serialize");
        let back: Event = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, ev);
    }
}

#[cfg(test)]
mod encounter_deck_event_tests {
    use super::*;

    #[test]
    fn encounter_deck_shuffled_serde_roundtrip() {
        let ev = Event::EncounterDeckShuffled;
        let json = serde_json::to_string(&ev).expect("serialize");
        let back: Event = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, ev);
    }
}

#[cfg(test)]
mod card_revealed_event_tests {
    use super::*;

    #[test]
    fn card_revealed_event_serde_roundtrip() {
        let ev = Event::CardRevealed {
            investigator: InvestigatorId(1),
            code: CardCode::new("_synth_treachery"),
            card_type: CardType::Treachery,
        };
        let json = serde_json::to_string(&ev).expect("serialize");
        let back: Event = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, ev);
    }
}

#[cfg(test)]
mod trauma_event_tests {
    use super::*;

    #[test]
    fn trauma_suffered_round_trips() {
        let e = Event::TraumaSuffered {
            investigator: InvestigatorId(1),
            kind: TraumaKind::Mental,
            amount: 1,
        };
        let json = serde_json::to_string(&e).expect("serialize");
        let back: Event = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(e, back);
    }
}
