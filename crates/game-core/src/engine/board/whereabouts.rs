//! Every card a [`GameState`] holds, each with its [`Whereabouts`]:
//! [`every_card`].
//!
//! The [board walk](super) visits the cards in play and the current act and
//! agenda, because those are the cards whose abilities act on the game. This
//! walk visits every card the state holds, wherever it is, so the multiset of
//! its codes is what a correct `apply` conserves: a card moved from one place
//! to another is walked once before and once after. The playout net's
//! card-conservation invariant reads it.
//!
//! It yields codes, not instances, because only a card in play carries a
//! [`CardInstanceId`](crate::state::CardInstanceId); a deck, a hand, a pile
//! and limbo hold bare [`CardCode`]s.
//!
//! Three choices keep the multiset fixed across a correct `apply`:
//!
//! - **The whole act and agenda decks** are walked, not the current act and
//!   agenda, so an act advancing (Trapped 01108 to The Barrier 01109) moves no
//!   card out of the walk.
//! - **The board's own cards** — each location, each enemy, each investigator
//!   card — are walked in play, so the Study 01111 leaving play for the
//!   removed-from-game pile, or the set-aside Ghoul Priest 01116 spawning, is
//!   a move.
//! - **Limbo is walked on every frame that holds a card**, the encounter
//!   deck's own cards included: elimination's
//!   [`take_limbo_cards`](crate::state::Continuation::take_limbo_cards) skips
//!   those, because only their frame's disposal may file them, but they are
//!   still the state's cards.
//!
//! Limbo is not a zone (`GLOSSARY.md`, **Limbo**), which is why a card's place
//! here is its *whereabouts* rather than its zone.

use card_dsl::card_data::CardCode;

use crate::engine::board::{walk, Placement};
use crate::engine::NativeOp;
use crate::state::{
    ActionResolutionFrame, ActionResume, Continuation, GameState, InvestigatorId, NativeTailFrame,
    PlayFromHandFrame, SlotDiscardFrame, SpawnChoiceFrame,
};

/// Where a card the state holds is: a zone, a place on the board, or limbo on
/// the continuation frame holding it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Whereabouts {
    /// In play, at that [`Placement`] on the board walk: an investigator card,
    /// a card in a play or threat area, a location or enemy card, an
    /// attachment, or a card put into play at a location. Never
    /// [`Placement::Act`] or [`Placement::Agenda`]: the act and agenda are
    /// walked in their decks.
    InPlay(Placement),
    /// In the investigator's deck.
    Deck(InvestigatorId),
    /// In the investigator's hand.
    Hand(InvestigatorId),
    /// In the investigator's discard pile.
    Discard(InvestigatorId),
    /// A weakness set aside from the investigator's opening hand
    /// ([`Investigator::setaside`](crate::state::Investigator::setaside)).
    OpeningHandSetAside(InvestigatorId),
    /// A card the investigator owns, removed from the game
    /// ([`Investigator::removed_from_game`](crate::state::Investigator::removed_from_game)).
    RemovedFromGame(InvestigatorId),
    /// In the encounter deck.
    EncounterDeck,
    /// In the encounter discard pile.
    EncounterDiscard,
    /// Set aside by the scenario
    /// ([`GameState::set_aside_cards`](crate::state::GameState::set_aside_cards)).
    ScenarioSetAside,
    /// In the victory display.
    VictoryDisplay,
    /// A card no investigator owns, removed from the game
    /// ([`GameState::removed_from_game`](crate::state::GameState::removed_from_game)).
    ScenarioRemovedFromGame,
    /// In the act deck: the current act, and every act before or after it.
    ActDeck,
    /// In the agenda deck: the current agenda, and every agenda before or
    /// after it.
    AgendaDeck,
    /// In **limbo**, in no zone, held by a continuation frame of that kind.
    Limbo(LimboFrame),
}

/// The kind of continuation frame holding a card in limbo: one variant per
/// [`Continuation`] kind that can hold one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LimboFrame {
    /// A card being played, across its attacks of opportunity
    /// ([`ActionResume::PlayCard`] on an [`ActionResolutionFrame`]).
    ActionResolution,
    /// A card being played, across its effect ([`PlayFromHandFrame`]).
    PlayFromHand,
    /// An asset mid-entry while its controller makes room
    /// ([`SlotDiscardFrame`]).
    SlotDiscard,
    /// A resolving encounter card, whoever owns it
    /// ([`EncounterCardFrame`](crate::state::EncounterCardFrame)).
    EncounterCard,
    /// A drawn enemy waiting for its spawn choice ([`SpawnChoiceFrame`]).
    SpawnChoice,
    /// A card committed to a skill test
    /// ([`InFlightSkillTest::committed`](crate::state::InFlightSkillTest::committed)).
    SkillTest,
    /// A card a native took off the encounter deck, which an op it deferred
    /// has yet to discard or resolve ([`NativeTailFrame`]).
    NativeTail,
}

/// Every card `state` holds, each with its [`Whereabouts`].
///
/// The cards in play come first, in board-walk order; then each
/// investigator's deck, hand, discard pile, opening-hand set-aside and
/// removed-from-game pile, by id; then the encounter deck and discard pile, the
/// scenario's set-aside cards, the victory display, the scenario's
/// removed-from-game pile, the act deck and the agenda deck; then the limbo
/// cards on the continuation stack, bottom frame first. Unfiltered: an
/// eliminated investigator's cards are on it.
#[must_use]
pub(crate) fn every_card(state: &GameState) -> Vec<(&CardCode, Whereabouts)> {
    fn pile<'a>(
        cards: impl IntoIterator<Item = &'a CardCode>,
        at: Whereabouts,
    ) -> impl Iterator<Item = (&'a CardCode, Whereabouts)> {
        cards.into_iter().map(move |code| (code, at))
    }
    let mut walked: Vec<_> = walk(state)
        .into_iter()
        .filter(|card| !matches!(card.placement, Placement::Act | Placement::Agenda))
        .map(|card| (card.code(), Whereabouts::InPlay(card.placement)))
        .collect();
    for (&id, inv) in &state.investigators {
        walked.extend(pile(&inv.deck, Whereabouts::Deck(id)));
        walked.extend(pile(&inv.hand, Whereabouts::Hand(id)));
        walked.extend(pile(&inv.discard, Whereabouts::Discard(id)));
        walked.extend(pile(&inv.setaside, Whereabouts::OpeningHandSetAside(id)));
        walked.extend(pile(
            &inv.removed_from_game,
            Whereabouts::RemovedFromGame(id),
        ));
    }
    walked.extend(pile(&state.encounter_deck, Whereabouts::EncounterDeck));
    walked.extend(pile(
        &state.encounter_discard,
        Whereabouts::EncounterDiscard,
    ));
    walked.extend(pile(&state.set_aside_cards, Whereabouts::ScenarioSetAside));
    walked.extend(pile(&state.victory_display, Whereabouts::VictoryDisplay));
    walked.extend(pile(
        &state.removed_from_game,
        Whereabouts::ScenarioRemovedFromGame,
    ));
    walked.extend(pile(
        state.act_deck.iter().map(|act| &act.code),
        Whereabouts::ActDeck,
    ));
    walked.extend(pile(
        state.agenda_deck.iter().map(|agenda| &agenda.code),
        Whereabouts::AgendaDeck,
    ));
    for frame in &state.continuations {
        walked.extend(limbo(frame));
    }
    walked
}

/// The cards `frame` holds in limbo, each with the frame's kind.
///
/// Exhaustive with no wildcard, over the frames, the [`ActionResume`] inside
/// an action resolution and the [`NativeOp`]s on a native tail, so a new one
/// does not compile until it has answered. A frame that only *names* a card
/// that is somewhere else (a window candidate, a test's origin card, an
/// advancing act's code) holds none.
fn limbo(frame: &Continuation) -> Vec<(&CardCode, Whereabouts)> {
    let (kind, held): (LimboFrame, Vec<&CardCode>) = match frame {
        Continuation::ActionResolution(ActionResolutionFrame { resume, .. }) => match resume {
            ActionResume::PlayCard { card } => {
                (LimboFrame::ActionResolution, card.iter().collect())
            }
            ActionResume::Move { .. }
            | ActionResume::Investigate
            | ActionResume::Resource
            | ActionResume::Engage { .. }
            | ActionResume::Draw
            | ActionResume::Fight { .. }
            | ActionResume::Evade { .. }
            | ActionResume::ActivateAbility { .. } => return Vec::new(),
        },
        Continuation::PlayFromHand(PlayFromHandFrame { card, .. }) => {
            (LimboFrame::PlayFromHand, card.iter().collect())
        }
        Continuation::SlotDiscard(SlotDiscardFrame { card, .. }) => (
            LimboFrame::SlotDiscard,
            card.iter().map(|asset| &asset.code).collect(),
        ),
        Continuation::EncounterCard(frame) => (
            LimboFrame::EncounterCard,
            frame.in_limbo().into_iter().collect(),
        ),
        Continuation::SpawnChoice(SpawnChoiceFrame { card, .. }) => {
            (LimboFrame::SpawnChoice, card.iter().collect())
        }
        Continuation::SkillTest(test) => (
            LimboFrame::SkillTest,
            test.committed.iter().map(|card| &card.code).collect(),
        ),
        Continuation::NativeTail(NativeTailFrame { ops, next, .. }) => (
            LimboFrame::NativeTail,
            ops.iter().skip(*next).filter_map(op_limbo).collect(),
        ),
        Continuation::TimingPointWindow(_)
        | Continuation::FastWindow(_)
        | Continuation::AdvanceReverse(_)
        | Continuation::AcknowledgeForced(_)
        | Continuation::AcknowledgeDraw(_)
        | Continuation::HunterMove(_)
        | Continuation::EngagementTie(_)
        | Continuation::TurnChoice(_)
        | Continuation::HandSizeDiscard(_)
        | Continuation::EmitEvent(_)
        | Continuation::TimingPoint(_)
        | Continuation::SubstitutionPrompt(_)
        | Continuation::Mulligan(_)
        | Continuation::EncounterDraw(_)
        | Continuation::MoveEnter(_)
        | Continuation::AdditionalActionChoice(_)
        | Continuation::HandDiscardCost(_)
        // Each is still in its drawer's hand or discard pile.
        | Continuation::WaitingWeaknesses(_)
        | Continuation::ClueAllocation(_)
        | Continuation::MythosPhase(_)
        | Continuation::InvestigationPhase(_)
        | Continuation::EnemyPhase(_)
        | Continuation::UpkeepPhase(_)
        | Continuation::InvestigatorTurn(_)
        | Continuation::AttackLoop(_)
        | Continuation::DealDamage(_)
        | Continuation::Effect(_)
        | Continuation::ScenarioEnd(_)
        | Continuation::Elimination(_)
        | Continuation::EffectBase(_)
        | Continuation::ScenarioSetup(_) => return Vec::new(),
    };
    held.into_iter()
        .map(|code| (code, Whereabouts::Limbo(kind)))
        .collect()
}

/// The card a deferred `op` holds in limbo until it runs: one a native took
/// off the encounter deck and has yet to discard or resolve (Rise of the
/// Ghouls 01106). Every other op holds none. A
/// [`PutSetAsideCardIntoPlay`](NativeOp::PutSetAsideCardIntoPlay) only names
/// its card, which stays set aside until the op runs.
fn op_limbo(op: &NativeOp) -> Option<&CardCode> {
    match op {
        NativeOp::DiscardEncounterCard { code, .. }
        | NativeOp::ResolveEncounterCard { code, .. } => Some(code),
        NativeOp::DealHarm { .. }
        | NativeOp::DealHarmToEach { .. }
        | NativeOp::DefeatInvestigators { .. }
        | NativeOp::SufferTrauma { .. }
        | NativeOp::AdjustExperience { .. }
        | NativeOp::RecordNote { .. }
        | NativeOp::CrossOutNote { .. }
        | NativeOp::DealDamageToEnemy { .. }
        | NativeOp::PutSetAsideCardIntoPlay { .. }
        | NativeOp::RevealLocation { .. }
        | NativeOp::RelocateEnemy { .. }
        | NativeOp::PlaceInvestigator { .. }
        | NativeOp::MoveInvestigator { .. }
        | NativeOp::EngageReadyEnemies
        | NativeOp::PlaceDoom { .. }
        | NativeOp::RemoveClues { .. }
        | NativeOp::DiscardAllResources { .. }
        | NativeOp::DiscardFromHand { .. }
        | NativeOp::RemoveDiscardPileFromGame { .. }
        | NativeOp::ReshuffleEncounterDiscard
        | NativeOp::RoundEndAdvance { .. }
        | NativeOp::SubstituteSkillUntilEndOfRound { .. }
        | NativeOp::PreventAttacksUntilEndOfRound { .. }
        | NativeOp::ReturnCommittedCardToHand { .. }
        | NativeOp::DiscardAfterThisTest { .. }
        | NativeOp::Resolution(_)
        // A setup's op names cards that come out of the box when it runs, so
        // no zone or frame holds them before that.
        | NativeOp::Setup(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use card_dsl::dsl::SkillTestKind;

    use super::*;
    use crate::state::{
        AssetEntry, CardInPlay, CardInstanceId, CommittedCard, EncounterCardFrame,
        EncounterCardStep, EnemyId, GameStateBuilder, Investigator, LocationId, Owner, SkillKind,
        SkillTestId, SpawnCandidates, TailSource, Zone,
    };
    use crate::test_support::{
        act, agenda, enemy, from_frames_unchecked, location, seat, test_encounter_card,
        test_skill_test, TEST_INV, TEST_REGISTRIES,
    };

    const ROLAND: InvestigatorId = InvestigatorId(1);
    const STUDY: LocationId = LocationId(1);
    const GHOUL: EnemyId = EnemyId(1);

    /// Assert `code` is walked exactly once on `state`, at `whereabouts`.
    #[track_caller]
    fn assert_walked_once(state: &GameState, code: &str, whereabouts: Whereabouts) {
        let at: Vec<Whereabouts> = every_card(state)
            .into_iter()
            .filter(|(walked, _)| walked.as_str() == code)
            .map(|(_, at)| at)
            .collect();
        assert_eq!(at, vec![whereabouts], "{code} is walked once, there");
    }

    fn investigator(state: &mut GameState) -> &mut Investigator {
        state
            .investigators
            .get_mut(&ROLAND)
            .expect("Roland is seated")
    }

    fn builder_with_test_registries() -> GameStateBuilder {
        GameStateBuilder::new().with_registries(TEST_REGISTRIES)
    }

    #[test]
    fn a_state_holding_no_cards_walks_nothing() {
        let state = GameStateBuilder::new().build();
        assert!(every_card(&state).is_empty());
    }

    #[test]
    fn a_card_in_hand_is_walked_there() {
        let state = builder_with_test_registries()
            .with_seat(seat(ROLAND.0).hand(["_hand"]))
            .build();
        assert_walked_once(&state, "_hand", Whereabouts::Hand(ROLAND));
    }

    #[test]
    fn a_card_in_a_deck_is_walked_there() {
        let state = builder_with_test_registries()
            .with_seat(seat(ROLAND.0).deck(["_deck"]))
            .build();
        assert_walked_once(&state, "_deck", Whereabouts::Deck(ROLAND));
    }

    #[test]
    fn a_card_in_a_discard_pile_is_walked_there() {
        let state = builder_with_test_registries()
            .with_seat(seat(ROLAND.0).discard(["_discard"]))
            .build();
        assert_walked_once(&state, "_discard", Whereabouts::Discard(ROLAND));
    }

    #[test]
    fn a_weakness_set_aside_from_the_opening_hand_is_walked_there() {
        let mut state = builder_with_test_registries()
            .with_seat(seat(ROLAND.0))
            .build();
        investigator(&mut state)
            .setaside
            .push(CardCode::new("_setaside"));
        assert_walked_once(
            &state,
            "_setaside",
            Whereabouts::OpeningHandSetAside(ROLAND),
        );
    }

    #[test]
    fn a_card_an_investigator_owns_removed_from_the_game_is_walked_there() {
        let mut state = builder_with_test_registries()
            .with_seat(seat(ROLAND.0))
            .build();
        investigator(&mut state)
            .removed_from_game
            .push(CardCode::new("_removed"));
        assert_walked_once(&state, "_removed", Whereabouts::RemovedFromGame(ROLAND));
    }

    #[test]
    fn a_card_in_the_encounter_deck_is_walked_there() {
        let state = GameStateBuilder::new()
            .with_encounter_deck(["_encounter"])
            .build();
        assert_walked_once(&state, "_encounter", Whereabouts::EncounterDeck);
    }

    #[test]
    fn a_card_in_the_encounter_discard_is_walked_there() {
        let state = GameStateBuilder::new()
            .with_encounter_discard(["_encounter"])
            .build();
        assert_walked_once(&state, "_encounter", Whereabouts::EncounterDiscard);
    }

    #[test]
    fn a_card_the_scenario_set_aside_is_walked_there() {
        let mut state = GameStateBuilder::new().build();
        state.set_aside_cards.push(CardCode::new("_setaside"));
        assert_walked_once(&state, "_setaside", Whereabouts::ScenarioSetAside);
    }

    #[test]
    fn a_card_in_the_victory_display_is_walked_there() {
        let mut state = GameStateBuilder::new().build();
        state.victory_display.push(CardCode::new("_victory"));
        assert_walked_once(&state, "_victory", Whereabouts::VictoryDisplay);
    }

    #[test]
    fn a_card_no_investigator_owns_removed_from_the_game_is_walked_there() {
        let mut state = GameStateBuilder::new().build();
        state.removed_from_game.push(CardCode::new("_removed"));
        assert_walked_once(&state, "_removed", Whereabouts::ScenarioRemovedFromGame);
    }

    /// The whole act deck, so an act advancing moves no card out of the walk.
    #[test]
    fn every_act_in_the_act_deck_is_walked_there_not_only_the_current_one() {
        let state = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_act_deck([act("_act1", 2), act("_act2", 3)])
            .build();
        assert_eq!(state.act_index, 0, "the first act is current");
        assert_walked_once(&state, "_act1", Whereabouts::ActDeck);
        assert_walked_once(&state, "_act2", Whereabouts::ActDeck);
    }

    #[test]
    fn every_agenda_in_the_agenda_deck_is_walked_there_not_only_the_current_one() {
        let state = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_agenda_deck([agenda("_agenda1", 2), agenda("_agenda2", 3)])
            .build();
        assert_eq!(state.agenda_index, 0, "the first agenda is current");
        assert_walked_once(&state, "_agenda1", Whereabouts::AgendaDeck);
        assert_walked_once(&state, "_agenda2", Whereabouts::AgendaDeck);
    }

    /// One card in each place on the board, as the `board` module's tests
    /// stage it: Roland's investigator card, play area and threat area; the
    /// Study, its attachment and the card at it; and the ghoul and its
    /// attachment.
    fn board() -> GameState {
        let card = |code: &str, instance: u32, owner: Owner| {
            CardInPlay::enter_play(CardCode::new(code), CardInstanceId(instance), owner)
        };
        builder_with_test_registries()
            .with_location(
                location(STUDY)
                    .code("_study")
                    .attachments([card("_study_attachment", 40, Owner::EncounterDeck)])
                    .cards_at_location([card("_at_study", 60, Owner::Scenario)]),
            )
            .with_enemy(enemy(GHOUL).code("_ghoul").at(STUDY).attachments([card(
                "_ghoul_attachment",
                50,
                Owner::EncounterDeck,
            )]))
            .with_seat(
                seat(ROLAND.0)
                    .at(STUDY)
                    .in_play(["01020"])
                    .threat_area(["01007"]),
            )
            .build()
    }

    #[test]
    fn an_investigator_card_is_walked_in_play() {
        assert_walked_once(
            &board(),
            TEST_INV,
            Whereabouts::InPlay(Placement::InvestigatorCard(ROLAND)),
        );
    }

    #[test]
    fn a_card_in_a_play_area_is_walked_in_play() {
        assert_walked_once(
            &board(),
            "01020",
            Whereabouts::InPlay(Placement::PlayArea(ROLAND)),
        );
    }

    #[test]
    fn a_card_in_a_threat_area_is_walked_in_play() {
        assert_walked_once(
            &board(),
            "01007",
            Whereabouts::InPlay(Placement::ThreatArea(ROLAND)),
        );
    }

    #[test]
    fn a_location_card_is_walked_in_play() {
        assert_walked_once(
            &board(),
            "_study",
            Whereabouts::InPlay(Placement::Location(STUDY)),
        );
    }

    #[test]
    fn a_card_attached_to_a_location_is_walked_in_play() {
        assert_walked_once(
            &board(),
            "_study_attachment",
            Whereabouts::InPlay(Placement::LocationAttachment(STUDY)),
        );
    }

    #[test]
    fn a_card_put_into_play_at_a_location_is_walked_in_play() {
        assert_walked_once(
            &board(),
            "_at_study",
            Whereabouts::InPlay(Placement::AtLocation(STUDY)),
        );
    }

    #[test]
    fn an_enemy_card_is_walked_in_play() {
        assert_walked_once(
            &board(),
            "_ghoul",
            Whereabouts::InPlay(Placement::Enemy(GHOUL)),
        );
    }

    #[test]
    fn a_card_attached_to_an_enemy_is_walked_in_play() {
        assert_walked_once(
            &board(),
            "_ghoul_attachment",
            Whereabouts::InPlay(Placement::EnemyAttachment(GHOUL)),
        );
    }

    /// The current act and agenda are on the board walk too, but this walk
    /// yields them once, in their decks.
    #[test]
    fn the_current_act_and_agenda_are_walked_once_in_their_decks() {
        let state = builder_with_test_registries()
            .with_act_deck([act("_act", 2)])
            .with_agenda_deck([agenda("_agenda", 3)])
            .build();
        assert_walked_once(&state, "_act", Whereabouts::ActDeck);
        assert_walked_once(&state, "_agenda", Whereabouts::AgendaDeck);
    }

    /// A state holding nothing but `frame` on its continuation stack.
    fn in_limbo(frame: impl Into<Continuation>) -> GameState {
        let mut state = GameStateBuilder::new().build();
        state.continuations = from_frames_unchecked([frame.into()]);
        state
    }

    #[test]
    fn a_card_played_across_its_attacks_of_opportunity_is_walked_in_limbo() {
        let state = in_limbo(Continuation::ActionResolution(ActionResolutionFrame {
            investigator: ROLAND,
            resume: ActionResume::PlayCard {
                card: Some(CardCode::new("_played")),
            },
        }));
        assert_walked_once(
            &state,
            "_played",
            Whereabouts::Limbo(LimboFrame::ActionResolution),
        );
    }

    #[test]
    fn a_card_played_from_hand_is_walked_in_limbo() {
        let state = in_limbo(Continuation::PlayFromHand(PlayFromHandFrame {
            investigator: ROLAND,
            card: Some(CardCode::new("_played")),
        }));
        assert_walked_once(
            &state,
            "_played",
            Whereabouts::Limbo(LimboFrame::PlayFromHand),
        );
    }

    #[test]
    fn an_asset_entering_while_room_is_made_is_walked_in_limbo() {
        let state = in_limbo(Continuation::SlotDiscard(SlotDiscardFrame {
            investigator: ROLAND,
            card: Some(CardInPlay::enter_play(
                CardCode::new("_entering"),
                CardInstanceId(1),
                Owner::Investigator(ROLAND),
            )),
            entry: AssetEntry::PlayedFromHand,
        }));
        assert_walked_once(
            &state,
            "_entering",
            Whereabouts::Limbo(LimboFrame::SlotDiscard),
        );
    }

    #[test]
    fn a_drawn_enemy_waiting_for_its_spawn_choice_is_walked_in_limbo() {
        let state = in_limbo(Continuation::SpawnChoice(SpawnChoiceFrame::new(
            CardCode::new("_drawn"),
            Owner::EncounterDeck,
            SpawnCandidates::Investigators(vec![ROLAND, InvestigatorId(2)]),
        )));
        assert_walked_once(
            &state,
            "_drawn",
            Whereabouts::Limbo(LimboFrame::SpawnChoice),
        );
    }

    /// The encounter deck's own card too, which elimination's
    /// `take_limbo_cards` leaves on the frame.
    #[test]
    fn a_resolving_encounter_card_is_walked_in_limbo_whoever_owns_it() {
        for owner in [Owner::EncounterDeck, Owner::Investigator(ROLAND)] {
            let state = in_limbo(Continuation::EncounterCard(EncounterCardFrame {
                owner,
                ..test_encounter_card(ROLAND, "_drawn")
            }));
            assert_walked_once(
                &state,
                "_drawn",
                Whereabouts::Limbo(LimboFrame::EncounterCard),
            );
        }
    }

    /// Once it has been discarded or has spawned the card is walked where it
    /// went, and its frame only names it.
    #[test]
    fn an_encounter_card_past_its_disposal_is_walked_nowhere_on_its_frame() {
        let state = in_limbo(Continuation::EncounterCard(EncounterCardFrame {
            step: EncounterCardStep::ReadSurge,
            ..test_encounter_card(ROLAND, "_drawn")
        }));
        assert!(every_card(&state)
            .iter()
            .all(|(code, _)| code.as_str() != "_drawn"));
        assert_eq!(
            state.resolving_encounter_card(),
            Some(&CardCode::new("_drawn"))
        );
    }

    #[test]
    fn a_card_committed_to_a_skill_test_is_walked_in_limbo() {
        let mut test = test_skill_test(
            SkillTestId(0),
            ROLAND,
            SkillKind::Willpower,
            SkillTestKind::Plain,
            2,
        );
        test.committed
            .push(CommittedCard::new(CardCode::new("_committed"), ROLAND));
        let state = in_limbo(Continuation::SkillTest(test));
        assert_walked_once(
            &state,
            "_committed",
            Whereabouts::Limbo(LimboFrame::SkillTest),
        );
    }

    /// Rise of the Ghouls 01106's dig: a card taken off the encounter deck,
    /// waiting on a deferred op to discard or resolve it. An op already run
    /// placed its card, and a set-aside card an op will put into play is still
    /// set aside, so neither is in limbo.
    #[test]
    fn an_encounter_card_a_deferred_op_has_yet_to_place_is_walked_in_limbo() {
        let state = in_limbo(Continuation::NativeTail(NativeTailFrame {
            source: TailSource::Native("_native".to_owned()),
            ops: vec![
                NativeOp::DiscardEncounterCard {
                    code: CardCode::new("_already_discarded"),
                    from: Zone::EncounterDeck,
                },
                NativeOp::DiscardEncounterCard {
                    code: CardCode::new("_to_discard"),
                    from: Zone::EncounterDeck,
                },
                NativeOp::ResolveEncounterCard {
                    investigator: ROLAND,
                    code: CardCode::new("_to_resolve"),
                },
                NativeOp::PutSetAsideCardIntoPlay {
                    code: CardCode::new("_still_set_aside"),
                    at: None,
                    owner: Owner::Scenario,
                },
            ],
            next: 1,
        }));
        let walked: Vec<_> = every_card(&state)
            .into_iter()
            .map(|(code, at)| (code.as_str(), at))
            .collect();
        let limbo = Whereabouts::Limbo(LimboFrame::NativeTail);
        assert_eq!(walked, vec![("_to_discard", limbo), ("_to_resolve", limbo)]);
    }
}
