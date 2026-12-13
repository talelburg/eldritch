//! Each [`Applied`]'s header, decided by [`LiveGame::commit`] from the game and
//! the prompt before the answer, on staged boards driven through real
//! commits.
//!
//! They run against `cards::TEST_REGISTRIES`, so a picked card's label is its
//! printed name and a weakness is one. The cards, all Core Set, verified
//! against `data/arkhamdb-snapshot/pack/core/core.json`:
//!
//! - **Perception 01090**, a skill with two \[intellect\] icons, and
//!   **Deduction 01039**, with one: two cards an Investigate takes as
//!   commits.
//! - **Guts 01089** and **Overpower 01091**: hand cards for a mulligan or a
//!   discard.
//! - **Cover Up 01007**, a weakness, which a mulligan's redraw sets aside.
//! - **Magnifying Glass 01030**, *"Fast."*, which keeps a player window open
//!   for its owner to pass.
//! - **Research Librarian 01032**, *"\[reaction\] After Research Librarian
//!   enters play: Search your deck for a \[\[Tome\]\] asset and add it to
//!   your hand."*, and **Medical Texts 01035** and **Old Book of Lore 01031**,
//!   two Tomes for it to choose between.
//! - **Beat Cop 01018**, 2 health and 2 sanity, to share an attack with.

use cards::TEST_REGISTRIES;
use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::enumerate::{PlaySource, TurnAction};
use game_core::engine::{HarmAmount, OptionId, OptionTarget};
use game_core::event::Event;
use game_core::state::{
    CardCode, ChaosBag, ChaosToken, DeckIndex, EnemyId, FastWindowKind, GameStateBuilder,
    InvestigatorId, LocationId, MythosPhaseFrame, MythosResume, Phase, PhaseStep, UpkeepPhaseFrame,
    UpkeepResume,
};
use game_core::test_support::{self, enemy, location, seat, BoardLookup as _, TestSession};
use protocol::event_log::{Answered, AnsweredShare, MultiPick};
use protocol::live::{Committed, LiveGame};
use protocol::logged_answer::{LoggedOption, LoggedResponse};
use protocol::{AccountId, Applied, Assignment, LogPosition};

use crate::common;

const INV: InvestigatorId = InvestigatorId(1);
const INV2: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);

/// The account holding [`INV`].
const TAL: AccountId = AccountId(1);
/// The account holding [`INV2`].
const SAM: AccountId = AccountId(2);

const PERCEPTION: &str = "01090";
const DEDUCTION: &str = "01039";
const GUTS: &str = "01089";
const OVERPOWER: &str = "01091";
const COVER_UP: &str = "01007";
const MAGNIFYING_GLASS: &str = "01030";
const RESEARCH_LIBRARIAN: &str = "01032";
const MEDICAL_TEXTS: &str = "01035";
const OLD_BOOK_OF_LORE: &str = "01031";
const BEAT_COP: &str = "01018";
const ANCIENT_EVILS: &str = "01166";
const RISE_OF_THE_GHOULS: &str = "01106";

/// The live game at the prompt `session` rests at, with [`INV`] held by
/// [`TAL`] and [`INV2`] by [`SAM`].
fn live_at(session: &TestSession) -> LiveGame {
    LiveGame::new(
        session.state().clone(),
        test_support::awaiting_request(session.prompt().clone()),
        Vec::new(),
        LogPosition(0),
        Assignment::from_iter([(INV, TAL), (INV2, SAM)]),
        TAL,
        TEST_REGISTRIES,
    )
}

/// `account` answers the live prompt with `response`, and the game commits
/// it. Returns the [`Applied`] `account` is sent.
fn answer(live: &mut LiveGame, account: AccountId, response: InputResponse) -> Applied {
    commit(live, account, response).applied_for(account)
}

/// `account` answers the live prompt with `response`, and the game commits
/// it.
fn commit(live: &mut LiveGame, account: AccountId, response: InputResponse) -> Committed {
    let investigator = common::prompt_request(live)
        .answerer(&response)
        .expect("the prompt names who answers it");
    let accepted = live
        .submit(
            account,
            live.prompt(),
            PlayerAction::ResolveInput {
                investigator,
                response,
            },
        )
        .unwrap_or_else(|refusal| panic!("the answer is refused: {refusal}"));
    live.commit(accepted)
}

/// The ids of the live prompt's options anchored to `targets`, in order.
fn options_at(live: &LiveGame, targets: &[OptionTarget]) -> Vec<OptionId> {
    let request = common::prompt_request(live);
    targets
        .iter()
        .map(|target| {
            request
                .options
                .iter()
                .find(|option| option.target.as_ref() == Some(target))
                .unwrap_or_else(|| panic!("no option anchored to {target:?}"))
                .id
        })
        .collect()
}

/// The anchor of the card at `hand_index` in `investigator`'s hand.
fn hand_card(investigator: InvestigatorId, hand_index: u8) -> OptionTarget {
    OptionTarget::HandCard {
        investigator,
        hand_index,
    }
}

/// The turn-menu answer that takes `action`.
fn take(live: &LiveGame, action: &TurnAction) -> InputResponse {
    InputResponse::PickSingle(common::turn_option(
        live.state(),
        TEST_REGISTRIES.cards,
        action,
    ))
}

/// A multi-pick of the options anchored to `targets`.
fn pick_several(live: &LiveGame, targets: &[OptionTarget]) -> InputResponse {
    InputResponse::PickMultiple {
        selected: options_at(live, targets),
    }
}

// ---- a pick ----------------------------------------------------------------

/// Two investigators at [`HERE`], with [`INV2`]'s turn open.
fn inv2s_turn() -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(HERE))
        .with_seating([INV, INV2])
        .open_turn(INV2)
        .session()
}

#[test]
fn another_investigators_pick_is_headed_by_them_and_its_label() {
    let mut live = live_at(&inv2s_turn());
    let response = take(&live, &TurnAction::Resource { investigator: INV2 });

    let applied = answer(&mut live, SAM, response);

    assert_eq!(applied.by, INV2);
    assert_eq!(
        applied.what,
        Answered::Pick {
            label: "Gain resource".into(),
            hidden: false,
        }
    );
}

/// [`INV`] has played Research Librarian 01032 and its reaction has resolved
/// into the search: *"Search your deck for a \[\[Tome\]\] asset and add it to
/// your hand."* The session rests at their pick among the two Tomes in their
/// deck.
fn searching_for_a_tome() -> TestSession {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(
            seat(1)
                .at(HERE)
                .hand([RESEARCH_LIBRARIAN])
                .deck([GUTS, MEDICAL_TEXTS, OVERPOWER, OLD_BOOK_OF_LORE])
                .resources(5),
        )
        .with_seat(seat(2).at(HERE))
        .with_seating([INV, INV2])
        .open_turn(INV)
        .session()
        .take(&TurnAction::PlayCard {
            investigator: INV,
            source: PlaySource::Hand(0),
        });
    let librarian = session.state().card(INV, RESEARCH_LIBRARIAN);
    session.pick(librarian)
}

#[test]
fn a_pick_from_a_searched_deck_is_headed_hidden() {
    let mut live = live_at(&searching_for_a_tome());
    let tome = options_at(
        &live,
        &[OptionTarget::DeckCard {
            investigator: INV,
            index: DeckIndex::new(1),
        }],
    );

    let applied = answer(&mut live, TAL, InputResponse::PickSingle(tome[0]));

    assert_eq!(
        applied.what,
        Answered::Pick {
            label: "Medical Texts".into(),
            hidden: true,
        }
    );
}

// ---- a commit, and the acknowledge after it --------------------------------

/// [`INV`] alone at [`HERE`] (shroud 2, 3 clues) with Perception and
/// Deduction in hand, their turn open, against a `+0` bag, and the acknowledge
/// pause on, as the server plays.
fn investigating() -> LiveGame {
    let mut state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).shroud(2).clues(3))
        .with_seat(seat(1).at(HERE).hand([PERCEPTION, DEDUCTION]))
        .with_seating([INV])
        .open_turn(INV)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .build();
    state.interactive_acknowledge = true;
    let mut live = live_at(&TestSession::new(state, TEST_REGISTRIES));
    let investigate = take(&live, &TurnAction::Investigate { investigator: INV });
    answer(&mut live, TAL, investigate);
    live
}

#[test]
fn a_commit_is_headed_by_the_cards_it_committed() {
    let mut live = investigating();
    let commit = pick_several(&live, &[hand_card(INV, 0), hand_card(INV, 1)]);

    let applied = answer(&mut live, TAL, commit);

    assert_eq!(
        applied.what,
        Answered::PickMultiple {
            picking: MultiPick::Commit,
            labels: vec!["Perception".into(), "Deduction".into()],
            hidden: false,
        }
    );
}

#[test]
fn an_empty_commit_is_headed_as_committing_nothing() {
    let mut live = investigating();

    let applied = answer(
        &mut live,
        TAL,
        InputResponse::PickMultiple {
            selected: Vec::new(),
        },
    );

    assert_eq!(
        applied.what,
        Answered::PickMultiple {
            picking: MultiPick::Commit,
            labels: Vec::new(),
            hidden: false,
        }
    );
}

#[test]
fn a_confirm_is_headed_as_a_confirm() {
    let mut live = investigating();
    answer(
        &mut live,
        TAL,
        InputResponse::PickMultiple {
            selected: Vec::new(),
        },
    );

    let applied = answer(&mut live, TAL, InputResponse::Confirm);

    assert_eq!(applied.what, Answered::Confirm);
}

// ---- a mulligan ------------------------------------------------------------

/// Setup's mulligan, [`INV`] asked first, with Guts and Overpower in hand and
/// `deck` as their deck, top first.
fn mulliganing(deck: &[&str]) -> LiveGame {
    live_at(
        &GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_location(location(HERE))
            .with_seat(
                seat(1)
                    .at(HERE)
                    .hand([GUTS, OVERPOWER])
                    .deck(deck.iter().copied()),
            )
            .with_seat(seat(2).at(HERE).hand([GUTS]).deck([GUTS]))
            .with_seating([INV, INV2])
            .with_mulligan_remaining([INV, INV2])
            .session(),
    )
}

#[test]
fn a_mulligan_is_headed_by_the_cards_it_redrew_hidden() {
    let mut live = mulliganing(&[PERCEPTION, DEDUCTION]);
    let redraw = pick_several(&live, &[hand_card(INV, 0), hand_card(INV, 1)]);

    let applied = answer(&mut live, TAL, redraw);

    assert_eq!(
        applied.what,
        Answered::PickMultiple {
            picking: MultiPick::Mulligan,
            labels: vec!["Guts".into(), "Overpower".into()],
            hidden: true,
        }
    );
}

#[test]
fn an_empty_mulligan_is_headed_as_keeping_the_opening_hand() {
    let mut live = mulliganing(&[PERCEPTION, DEDUCTION]);

    let applied = answer(
        &mut live,
        TAL,
        InputResponse::PickMultiple {
            selected: Vec::new(),
        },
    );

    assert_eq!(
        applied.what,
        Answered::PickMultiple {
            picking: MultiPick::Mulligan,
            labels: Vec::new(),
            hidden: true,
        }
    );
}

/// The header is the same for every account: an account not holding the
/// investigator who mulliganed reads the same one card, hidden, and counts it
/// when it prints the batch.
#[test]
fn another_accounts_header_for_a_one_card_mulligan_names_the_card_hidden() {
    let mut live = mulliganing(&[PERCEPTION, DEDUCTION]);
    let redraw = pick_several(&live, &[hand_card(INV, 0)]);

    let applied = commit(&mut live, TAL, redraw).applied_for(SAM);

    assert_eq!(applied.by, INV);
    assert_eq!(
        applied.what,
        Answered::PickMultiple {
            picking: MultiPick::Mulligan,
            labels: vec!["Guts".into()],
            hidden: true,
        }
    );
}

/// The engine sets aside a weakness drawn into a mulligan's redraw in the
/// mulligan's own batch, so the batch every account is sent under a
/// mulligan's header carries `WeaknessSetAside`, which each account's log
/// masks or names by who holds the investigator.
#[test]
fn a_weakness_set_aside_in_a_mulligan_arrives_in_the_mulligans_batch() {
    let mut live = mulliganing(&[COVER_UP, PERCEPTION, DEDUCTION]);
    let redraw = pick_several(&live, &[hand_card(INV, 0)]);

    let applied = commit(&mut live, TAL, redraw).applied_for(SAM);

    assert_eq!(
        applied.what,
        Answered::PickMultiple {
            picking: MultiPick::Mulligan,
            labels: vec!["Guts".into()],
            hidden: true,
        }
    );
    assert!(
        applied.events.contains(&Event::WeaknessSetAside {
            investigator: INV,
            code: CardCode::new(COVER_UP),
        }),
        "the batch sets Cover Up aside: {:?}",
        applied.events
    );
}

// ---- a hand-size discard ---------------------------------------------------

#[test]
fn a_hand_size_discard_is_headed_by_the_cards_it_discarded() {
    let mut live = live_at(
        &GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_location(location(HERE))
            .with_seat(seat(1).at(HERE).hand([GUTS; 9]))
            .with_seat(seat(2).at(HERE).hand([GUTS; 9]))
            .with_seating([INV, INV2])
            .with_phase(Phase::Upkeep)
            .with_phase_anchor(UpkeepPhaseFrame {
                resume: UpkeepResume::Begins,
            })
            .with_hand_size_discard_pending([INV, INV2])
            .session(),
    );
    let discard = pick_several(&live, &[hand_card(INV, 0)]);

    let applied = answer(&mut live, TAL, discard);

    assert_eq!(
        applied.what,
        Answered::PickMultiple {
            picking: MultiPick::HandSizeDiscard,
            labels: vec!["Guts".into()],
            hidden: false,
        }
    );
}

/// A multi-pick on a frame that takes none: no prompt asks for one, so this
/// is decided off a state and prompt no game reaches.
#[test]
fn a_multi_pick_on_an_unrecognised_frame_is_headed_as_a_plain_pick() {
    let before = GameStateBuilder::new()
        .with_seat(seat(1))
        .with_seat(seat(2))
        .build();
    let picked = LoggedResponse::PickMultiple {
        options: vec![LoggedOption {
            id: OptionId(0),
            label: "Guts".into(),
            target: None,
            investigator: None,
        }],
    };

    let what = Answered::of(
        &before,
        &test_support::awaiting_commit_input("Pick", &[0]),
        &picked,
    );

    assert_eq!(
        what,
        Answered::PickMultiple {
            picking: MultiPick::Unrecognised,
            labels: vec!["Guts".into()],
            hidden: false,
        }
    );
}

// ---- an assigned deal -----------------------------------------------------

/// An attack for 2 damage and 1 horror, shared with a Beat Cop. Each card is
/// named with its own amounts, in the order the answer gives them rather than
/// the prompt's.
#[test]
fn an_assigned_deal_is_headed_by_each_cards_share() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(
            seat(1)
                .as_card("01001")
                .at(HERE)
                .in_play([BEAT_COP])
                .deck([GUTS]),
        )
        .with_seat(seat(2).at(HERE))
        .with_enemy(
            enemy(EnemyId(7))
                .attack_damage(2)
                .attack_horror(1)
                .engaged_with(INV),
        )
        .open_turn(INV)
        .session()
        .take(&TurnAction::Draw { investigator: INV });
    let mut live = live_at(&session);
    let state = session.state();
    let cards = [state.investigator_card(INV), state.card(INV, BEAT_COP)];
    let ids = options_at(&live, &cards);

    let shares = test_support::assign_by_id(&[(ids[0].0, 0, 1), (ids[1].0, 2, 0)]);
    let applied = answer(&mut live, TAL, shares);

    let share = |label: &str, amount| AnsweredShare {
        label: label.into(),
        amount,
    };
    assert_eq!(
        applied.what,
        Answered::Assign {
            shares: vec![
                share("Roland Banks", HarmAmount::new(0, 1)),
                share("Beat Cop", HarmAmount::new(2, 0)),
            ]
        }
    );
}

// ---- a pass ----------------------------------------------------------------

#[test]
fn a_pass_is_headed_as_a_pass() {
    let mut live = live_at(
        &GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_location(location(HERE).clues(1))
            .with_seat(seat(1).at(HERE).hand([MAGNIFYING_GLASS]))
            .with_seat(seat(2).at(HERE))
            .with_seating([INV, INV2])
            .open_turn(INV)
            .with_open_window(FastWindowKind::Phase(PhaseStep::TurnPlayerWindow))
            .session(),
    );

    let applied = answer(&mut live, TAL, InputResponse::Skip);

    assert_eq!(applied.what, Answered::Pass);
}

// ---- the encounter draw ----------------------------------------------------

/// The Mythos draw is an option-less `Confirm`: only the prompt it answered,
/// anchored to the encounter deck, says what was confirmed.
#[test]
fn a_confirm_of_the_encounter_draw_is_headed_as_the_draw() {
    let mut live = live_at(
        &GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_location(location(HERE))
            .with_seat(seat(1).at(HERE))
            .with_seat(seat(2).at(HERE))
            .with_seating([INV, INV2])
            .with_phase(Phase::Mythos)
            .with_phase_anchor(MythosPhaseFrame {
                resume: MythosResume::AfterDraws,
            })
            .with_mythos_draw_remaining([INV, INV2])
            .with_agenda_deck([RISE_OF_THE_GHOULS])
            .with_encounter_deck([ANCIENT_EVILS, ANCIENT_EVILS])
            .session(),
    );

    let applied = answer(&mut live, TAL, InputResponse::Confirm);

    assert_eq!(applied.what, Answered::DrawEncounterCard);
}
