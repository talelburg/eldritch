//! Every control of the live prompt has one home, and the account answering
//! can reach it: the home is drawn, or a closed tab signposts it.
//!
//! The states are built by hand at [the table](crate::test_table): Tal holds
//! Roland and Agnes, Sam holds Daisy, and everyone stands in the Study.

use super::*;

/// A Ghoul Minion 01160.
const GHOUL: EnemyId = EnemyId(20);
/// The Hallway 01112, where nobody stands.
const HALLWAY: LocationId = LocationId(11);
/// Roland's Machete 01020, in his play area.
const MACHETE: CardInstanceId = CardInstanceId(30);

/// Where each control of the live prompt is, on `state`'s client with the tab
/// it settles on open, asserting that every one has a home it can reach.
fn reached(state: &ClientState) -> Vec<(Control, Home)> {
    reached_with(state, OpenTab::default().settle(state))
}

/// [`reached`], with `open_tab` open.
fn reached_with(state: &ClientState, open_tab: OpenTab) -> Vec<(Control, Home)> {
    let controls = controls(state, open_tab);
    assert!(!controls.is_empty(), "the account answers no control");
    controls
        .into_iter()
        .map(|control| match control {
            ControlHome::At {
                control,
                home,
                reach,
            } => {
                assert_ne!(reach, Reach::Hidden, "{control:?} is hidden");
                (control, home)
            }
            ControlHome::Nowhere(control) => panic!("{control:?} has no home"),
        })
        .collect()
}

/// The tab of `investigator`, clicked open at the prompt `state` rests at.
fn clicked_open(state: &ClientState, investigator: InvestigatorId) -> OpenTab {
    OpenTab {
        tab: TabPick::Clicked(investigator),
        prompt: Some(state.prompt),
    }
}

/// The table, everyone in the Study, with the Hallway beside it and the
/// Ghoul engaged with Daisy, still to be built.
fn the_board() -> GameStateBuilder {
    seated_in_the_study()
        .with_location(location(HALLWAY).as_card("01112"))
        .with_enemy(enemy(GHOUL).as_card("01160").engaged_with(DAISY))
}

/// Roland's open-turn menu offering `options`.
fn rolands_turn(options: Vec<ChoiceOption>) -> InputRequest {
    rolands_pick("Choose an action", options).at(OptionTarget::TurnControl(ROLAND))
}

/// Roland's turn at `game`, on Tal's client, offering the one option anchored
/// to `anchor`.
fn rolands_turn_at(game: GameState, anchor: OptionTarget) -> ClientState {
    let option = ChoiceOption::new(OptionId(0), "Act").at(anchor);
    seen_at(TAL, game, rolands_turn(vec![option]))
}

/// Where the one option anchored to `anchor` homes on Roland's turn at `game`.
fn home_of(game: GameState, anchor: OptionTarget) -> Option<Home> {
    let state = rolands_turn_at(game, anchor);
    let option = &state.answerable_request().expect("Tal answers").options[0];
    home(option, &state)
}

/// Roland and Daisy share the Study, and a Ghoul is engaged with Daisy. On
/// Roland's turn his *Fight* is anchored to that Ghoul, which is drawn only in
/// Daisy's panel, and her tab is closed: the tab signposts it.
#[test]
fn a_fight_on_a_teammates_engaged_enemy_is_signposted_by_their_closed_tab() {
    let state = rolands_turn_at(the_board().build(), OptionTarget::Enemy(GHOUL));
    let open_tab = OpenTab::default().settle(&state);
    assert_eq!(open_tab.investigator(), Some(ROLAND));
    assert_eq!(
        controls(&state, open_tab),
        [ControlHome::At {
            control: Control::Option(OptionId(0)),
            home: Home::Panel(DAISY),
            reach: Reach::Signposted,
        }]
    );
}

/// The signpost is the glow on Daisy's closed tab, read from the same rule.
#[test]
fn a_closed_tab_glows_while_an_option_homes_in_its_panel() {
    let state = rolands_turn_at(the_board().build(), OptionTarget::Enemy(GHOUL));
    let placed = prompt_layout::layout(&state, OpenTab::default().settle(&state));
    assert!(tab_glows(&state, &placed, DAISY));
    assert!(!tab_glows(&state, &placed, AGNES));
}

/// Only a closed tab glows: the open tab's options glow on its own cards.
#[test]
fn the_open_tab_does_not_glow() {
    let state = rolands_turn_at(the_board().build(), OptionTarget::Enemy(GHOUL));
    let placed = prompt_layout::layout(&state, clicked_open(&state, DAISY));
    assert!(!tab_glows(&state, &placed, DAISY));
}

/// A location's option homes on the map.
#[test]
fn a_location_homes_on_the_map() {
    let state = rolands_turn_at(the_board().build(), OptionTarget::Location(STUDY));
    assert_eq!(reached(&state), [(Control::Option(OptionId(0)), Home::Map)]);
}

/// An enemy engaged with Roland homes in his panel, open on his turn.
#[test]
fn an_enemy_homes_in_the_panel_of_the_investigator_it_is_engaged_with() {
    let game = seated_in_the_study()
        .with_enemy(enemy(GHOUL).as_card("01160").engaged_with(ROLAND))
        .build();
    let state = rolands_turn_at(game, OptionTarget::Enemy(GHOUL));
    assert_eq!(
        reached(&state),
        [(Control::Option(OptionId(0)), Home::Panel(ROLAND))]
    );
}

/// An exhausted, unengaged enemy at Roland's location homes on the map.
#[test]
fn an_unengaged_enemy_homes_on_the_map() {
    let game = seated_in_the_study()
        .with_enemy(enemy(GHOUL).as_card("01160").at(STUDY).exhausted())
        .build();
    let state = rolands_turn_at(game, OptionTarget::Enemy(GHOUL));
    assert_eq!(reached(&state), [(Control::Option(OptionId(0)), Home::Map)]);
}

/// A card instance homes where the board draws it: an investigator's own
/// cards in their panel, a card at a location on the map.
#[test]
fn a_card_instance_homes_where_it_sits() {
    let mut game = the_board()
        .with_location(
            location(LocationId(12))
                .as_card("01113")
                .attachments([CardInPlay::enter_play(
                    CardCode::new("01168"),
                    CardInstanceId(40),
                    Owner::EncounterDeck,
                )])
                .cards_at_location([CardInPlay::enter_play(
                    CardCode::new("01117"),
                    CardInstanceId(41),
                    Owner::EncounterDeck,
                )]),
        )
        .build();
    let machete =
        CardInPlay::enter_play(CardCode::new("01020"), MACHETE, Owner::Investigator(AGNES));
    let frozen = CardInPlay::enter_play(
        CardCode::new("01164"),
        CardInstanceId(42),
        Owner::EncounterDeck,
    );
    let agnes = game.investigators.get_mut(&AGNES).expect("Agnes");
    agnes.cards_in_play.push(machete);
    agnes.threat_area.push(frozen);
    let daisys_card = game.investigators[&DAISY].card_anchor();

    for (anchor, expected) in [
        (daisys_card, Home::Panel(DAISY)),
        (OptionTarget::CardInstance(MACHETE), Home::Panel(AGNES)),
        (
            OptionTarget::CardInstance(CardInstanceId(42)),
            Home::Panel(AGNES),
        ),
        (OptionTarget::CardInstance(CardInstanceId(40)), Home::Map),
        (OptionTarget::CardInstance(CardInstanceId(41)), Home::Map),
    ] {
        let state = rolands_turn_at(game.clone(), anchor.clone());
        assert_eq!(
            reached(&state),
            [(Control::Option(OptionId(0)), expected)],
            "{anchor:?}"
        );
    }
}

/// Roland's hand cards, turn control, resource pool, deck and discard pile
/// home in his panel.
#[test]
fn an_investigators_own_anchors_home_in_their_panel() {
    for anchor in [
        OptionTarget::HandCard {
            investigator: ROLAND,
            hand_index: 0,
        },
        OptionTarget::HandCardByCode {
            investigator: ROLAND,
            code: CardCode::new("01020"),
        },
        OptionTarget::TurnControl(ROLAND),
        OptionTarget::ResourcePool(ROLAND),
        OptionTarget::PlayerDeck(ROLAND),
        OptionTarget::DiscardPile(ROLAND),
    ] {
        let state = rolands_turn_at(the_board().build(), anchor.clone());
        assert_eq!(
            reached(&state),
            [(Control::Option(OptionId(0)), Home::Panel(ROLAND))],
            "{anchor:?}"
        );
    }
}

/// The act and the agenda home on the scenario row.
#[test]
fn the_act_and_the_agenda_home_on_the_scenario_row() {
    for anchor in [OptionTarget::Act, OptionTarget::Agenda] {
        let state = rolands_turn_at(the_board().build(), anchor.clone());
        assert_eq!(
            reached(&state),
            [(Control::Option(OptionId(0)), Home::ScenarioRow)],
            "{anchor:?}"
        );
    }
}

/// A search of Roland's deck: each card homes in the card modal, and the
/// skippable search's Pass on Roland's strip.
#[test]
fn the_card_modal_carries_its_cards_and_the_strip_the_pass() {
    let search = rolands_pick(
        "Search your deck",
        vec![
            ChoiceOption::new(OptionId(0), "Take").at(OptionTarget::DeckCard {
                investigator: ROLAND,
                index: DeckIndex(0),
            }),
        ],
    )
    .at(OptionTarget::PlayerDeck(ROLAND))
    .skippable();
    let mut game = seated_in_the_study().build();
    game.investigators
        .get_mut(&ROLAND)
        .expect("Roland")
        .deck
        .push(CardCode::new("01020"));
    let state = seen_at(TAL, game, search);
    assert_eq!(
        reached(&state),
        [
            (Control::Option(OptionId(0)), Home::CardModal),
            (Control::Pass(ROLAND), Home::Strip(ROLAND)),
        ]
    );
}

/// The encounter deck's cards and either discard pile's home in the card modal
/// too, which is up for each choice among them.
#[test]
fn every_card_outside_play_homes_in_the_card_modal() {
    let look = rolands_pick(
        "Look at the encounter deck",
        vec![
            ChoiceOption::new(OptionId(0), "Place next").at(OptionTarget::EncounterDeckCard {
                index: DeckIndex(0),
            }),
        ],
    )
    .at(OptionTarget::LookedAtTopOfEncounterDeck { count: 1 });
    let game = seated_in_the_study().with_encounter_deck(["01166"]).build();
    let take = rolands_pick(
        "Take a card from your discard pile",
        vec![
            ChoiceOption::new(OptionId(0), "Take").at(OptionTarget::DiscardCard {
                investigator: ROLAND,
                index: DiscardIndex(0),
            }),
        ],
    )
    .at(OptionTarget::DiscardPile(ROLAND));
    let mut discarded = seated_in_the_study().build();
    discarded
        .investigators
        .get_mut(&ROLAND)
        .expect("Roland")
        .discard
        .push(CardCode::new("01020"));

    let draw = rolands_pick(
        "Search the encounter deck and discard pile",
        vec![
            ChoiceOption::new(OptionId(0), "Draw").at(OptionTarget::EncounterDiscardCard {
                index: DiscardIndex(0),
            }),
        ],
    )
    .at(OptionTarget::SearchedEncounterDeckAndDiscard);
    let encounter_discard = seated_in_the_study()
        .with_encounter_discard(["01169"])
        .build();

    for (game, request) in [(game, look), (discarded, take), (encounter_discard, draw)] {
        let state = seen_at(TAL, game, request);
        assert_eq!(
            reached(&state),
            [(Control::Option(OptionId(0)), Home::CardModal)]
        );
    }
}

/// Daisy has drawn Ancient Evils 01166: its Resolve homes in the drawn
/// card's modal, for Sam.
#[test]
fn the_drawn_card_homes_in_its_modal() {
    let state = watching(SAM, &daisy_drew_ancient_evils());
    assert_eq!(
        reached(&state),
        [(Control::Option(OptionId(0)), Home::DrawnCardModal)]
    );
}

/// `game` with Roland's Willpower test in flight, Guts 01089 committed.
fn testing(mut game: GameState) -> GameState {
    let mut test = test_support::test_skill_test(
        SkillTestId(0),
        ROLAND,
        SkillKind::Willpower,
        SkillTestKind::Plain,
        3,
    );
    test.committed = vec![CommittedCard::new(CardCode::new("01089"), ROLAND)];
    game.continuations = test_support::from_frames_unchecked(
        game.continuations
            .iter()
            .cloned()
            .chain([Continuation::SkillTest(test)]),
    );
    game
}

/// ST.7's result-order pick: a committed card's result homes on the
/// skill-test panel.
#[test]
fn a_committed_cards_result_homes_on_the_skill_test_panel() {
    let order = rolands_pick(
        "Choose which result of the skill test to apply next.",
        vec![
            ChoiceOption::new(OptionId(0), "Result of Guts").at(OptionTarget::CommittedCard {
                index: CommittedIndex(0),
            }),
        ],
    );
    let state = seen_at(TAL, testing(the_board().open_turn(ROLAND).build()), order);
    assert_eq!(
        reached(&state),
        [(Control::Option(OptionId(0)), Home::SkillTestPanel)]
    );
}

/// The acknowledgement pause's Confirm homes on the skill-test panel.
#[test]
fn the_acknowledgement_pause_homes_on_the_skill_test_panel() {
    let mut game = testing(the_board().open_turn(ROLAND).build());
    test_support::edit_skill_test(&mut game, |test| {
        test.verdict = Verdict::Final(Box::new(test_support::resolved_test(4, 3)));
    });
    let pause = InputRequest::confirm("Acknowledge the skill-test result.")
        .answered_by(Responder::Investigator(ROLAND));
    let state = seen_at(TAL, game, pause);
    assert_eq!(reached(&state), [(Control::Confirm, Home::SkillTestPanel)]);
}

/// An un-anchored `Confirm` with no pause live homes on the strip.
#[test]
fn an_unanchored_confirm_homes_on_the_strip() {
    let confirm =
        InputRequest::confirm("Something happened").answered_by(Responder::Investigator(ROLAND));
    let state = seen_at(TAL, the_board().build(), confirm);
    assert_eq!(reached(&state), [(Control::Confirm, Home::Strip(ROLAND))]);
}

/// The Mythos draw's Confirm, anchored to the encounter deck, homes on the
/// scenario row.
#[test]
fn the_mythos_draws_confirm_homes_on_the_scenario_row() {
    let draw = InputRequest::confirm("Draw an encounter card.")
        .at(OptionTarget::EncounterDeck)
        .answered_by(Responder::Investigator(ROLAND));
    let state = seen_at(TAL, the_board().build(), draw);
    assert_eq!(reached(&state), [(Control::Confirm, Home::ScenarioRow)]);
}

/// The open-turn menu: End turn homes on Roland's turn control, and an
/// un-anchored Investigate on his strip.
#[test]
fn an_unanchored_turn_action_homes_on_the_strip() {
    let menu = rolands_turn(vec![
        ChoiceOption::new(OptionId(0), "End turn").at(OptionTarget::TurnControl(ROLAND)),
        ChoiceOption::new(OptionId(1), "Investigate"),
    ]);
    let state = seen_at(TAL, the_board().build(), menu);
    assert_eq!(
        reached(&state),
        [
            (Control::Option(OptionId(0)), Home::Panel(ROLAND)),
            (Control::Option(OptionId(1)), Home::Strip(ROLAND)),
        ]
    );
}

/// Two weaknesses wait to resolve, one in Roland's hand and one Amnesia 01096
/// discarded: the first homes in his panel, on its hand card, and the second,
/// un-anchored, on his strip.
#[test]
fn a_hand_card_and_an_unanchored_option_home_in_the_panel_and_on_the_strip() {
    let order = rolands_pick(
        "Choose which weakness to resolve next.",
        vec![
            ChoiceOption::new(OptionId(0), "Cover Up").at(OptionTarget::HandCard {
                investigator: ROLAND,
                hand_index: 0,
            }),
            ChoiceOption::new(OptionId(1), "Paranoia"),
        ],
    );
    let state = seen_at(TAL, the_board().build(), order);
    assert_eq!(
        reached(&state),
        [
            (Control::Option(OptionId(0)), Home::Panel(ROLAND)),
            (Control::Option(OptionId(1)), Home::Strip(ROLAND)),
        ]
    );
}

/// First Aid 01019's branches: while the decision modal is up, every branch
/// homes on it, the one anchored to the asset as much as the un-anchored one.
#[test]
fn every_branch_of_a_decision_homes_on_its_modal() {
    let first_aid = CardInstanceId(31);
    let mut game = the_board().build();
    game.investigators
        .get_mut(&ROLAND)
        .expect("Roland")
        .cards_in_play
        .push(CardInPlay::enter_play(
            CardCode::new("01019"),
            first_aid,
            Owner::Investigator(ROLAND),
        ));
    let decision = rolands_pick(
        "Choose one",
        vec![
            ChoiceOption::new(OptionId(0), "Heal 1 damage")
                .at(OptionTarget::CardInstance(first_aid)),
            ChoiceOption::new(OptionId(1), "Heal 1 horror"),
        ],
    )
    .deciding();
    let state = seen_at(TAL, game, decision);
    assert_eq!(
        reached(&state),
        [
            (Control::Option(OptionId(0)), Home::DecisionModal),
            (Control::Option(OptionId(1)), Home::DecisionModal),
        ]
    );
}

/// A `PickMultiple`'s Confirm homes on the strip.
#[test]
fn a_pick_multiples_confirm_homes_on_the_strip() {
    let discard = InputRequest::pick_multiple(
        "Choose 1 card to discard",
        vec![
            ChoiceOption::new(OptionId(0), "Machete").at(OptionTarget::HandCard {
                investigator: ROLAND,
                hand_index: 0,
            }),
        ],
        PickCount::exactly(1),
    )
    .answered_by(Responder::Investigator(ROLAND));
    let state = seen_at(TAL, the_board().build(), discard);
    assert_eq!(
        reached(&state),
        [
            (Control::Option(OptionId(0)), Home::Panel(ROLAND)),
            (Control::Confirm, Home::Strip(ROLAND)),
        ]
    );
}

/// Agnes's damage to assign, while Tal has Roland's tab open: her card's
/// share and the Confirm are behind her closed tab, which says "needs you".
#[test]
fn an_assign_behind_a_closed_tab_is_signposted_by_needs_you() {
    let game = the_board().build();
    let agnes_card = game.investigators[&AGNES].card_anchor();
    let assign = InputRequest::assign(
        "Assign 1 damage",
        vec![ChoiceOption::new(OptionId(0), "Agnes Baker").at(agnes_card)],
        HarmAmount {
            damage: 1,
            horror: 0,
        },
    )
    .answered_by(Responder::Investigator(AGNES));
    let state = seen_at(TAL, game, assign);
    let open_tab = clicked_open(&state, ROLAND);
    assert_eq!(
        reached_with(&state, open_tab),
        [
            (Control::Option(OptionId(0)), Home::Panel(AGNES)),
            (Control::Confirm, Home::Strip(AGNES)),
        ]
    );
    // The glow is for options to pick, which an assign's are not.
    let placed = prompt_layout::layout(&state, open_tab);
    assert!(!tab_glows(&state, &placed, AGNES));
}

/// A window Roland and Agnes answer, each offered an un-anchored reaction:
/// each option and Pass homes on its own investigator's strip, and Agnes's,
/// behind her closed tab, says "needs you".
#[test]
fn in_a_window_two_answer_each_homes_on_their_own_strip() {
    let window = InputRequest::pick_single(
        "You may trigger",
        vec![
            ChoiceOption::new(OptionId(0), "Roland's reaction").offered_to(ROLAND),
            ChoiceOption::new(OptionId(1), "Agnes's reaction").offered_to(AGNES),
        ],
    )
    .skippable()
    .answered_by(Responder::Several);
    let state = seen_at(TAL, the_board().build(), window);
    assert_eq!(
        controls(&state, OpenTab::default().settle(&state))
            .iter()
            .map(|control| control.reach())
            .collect::<Vec<_>>(),
        [
            Reach::Drawn,
            Reach::Signposted,
            Reach::Drawn,
            Reach::Signposted
        ]
    );
    assert_eq!(
        reached(&state),
        [
            (Control::Option(OptionId(0)), Home::Strip(ROLAND)),
            (Control::Option(OptionId(1)), Home::Strip(AGNES)),
            (Control::Pass(ROLAND), Home::Strip(ROLAND)),
            (Control::Pass(AGNES), Home::Strip(AGNES)),
        ]
    );
}

/// The lead picks who takes the next turn, each choice on that investigator's
/// card: the lead's strip is above the board, Roland's panel is open, and
/// Agnes's and Daisy's closed tabs glow.
#[test]
fn a_leads_choice_on_investigator_cards_is_drawn_or_signposted() {
    let game = the_board().build();
    let on_card = |id: u32, investigator: InvestigatorId| {
        ChoiceOption::new(OptionId(id), "Take the next turn")
            .at(game.investigators[&investigator].card_anchor())
    };
    let next_turn = InputRequest::pick_single(
        "Choose who takes the next turn",
        vec![on_card(0, ROLAND), on_card(1, DAISY), on_card(2, AGNES)],
    )
    .answered_by(Responder::Lead(ROLAND));
    let state = seen_at(TAL, game.clone(), next_turn);
    assert_eq!(
        reached(&state),
        [
            (Control::Option(OptionId(0)), Home::Panel(ROLAND)),
            (Control::Option(OptionId(1)), Home::Panel(DAISY)),
            (Control::Option(OptionId(2)), Home::Panel(AGNES)),
        ]
    );
}

/// Sam, whom Roland's turn doesn't ask, gets no controls.
#[test]
fn an_account_the_prompt_does_not_ask_gets_no_controls() {
    let state = rolands_turn_at(the_board().build(), OptionTarget::Enemy(GHOUL));
    let sams = ClientState {
        you: Some(SAM),
        ..state
    };
    assert_eq!(controls(&sams, OpenTab::default().settle(&sams)), []);
}

/// An enemy's attachment is drawn nowhere today: it has no home.
#[test]
fn an_enemys_attachment_has_no_home() {
    let game =
        seated_in_the_study()
            .with_enemy(enemy(GHOUL).as_card("01160").at(STUDY).attachments([
                CardInPlay::enter_play(
                    CardCode::new("01168"),
                    CardInstanceId(40),
                    Owner::EncounterDeck,
                ),
            ]))
            .build();
    assert_eq!(
        home_of(game, OptionTarget::CardInstance(CardInstanceId(40))),
        None
    );
}

/// A card no longer on the board, in limbo or gone, has no home.
#[test]
fn a_card_off_the_board_has_no_home() {
    assert_eq!(
        home_of(
            the_board().build(),
            OptionTarget::CardInstance(CardInstanceId(99))
        ),
        None
    );
}

/// The anchors the engine gives a prompt's area, never an option, give an
/// option no home.
#[test]
fn an_area_only_anchor_has_no_home() {
    for anchor in [
        OptionTarget::SearchedTopOfDeck {
            investigator: ROLAND,
            count: 3,
        },
        OptionTarget::LookedAtTopOfDeck {
            investigator: ROLAND,
            count: 3,
        },
        OptionTarget::LookedAtTopOfEncounterDeck { count: 3 },
        OptionTarget::SearchedEncounterDeckAndDiscard,
    ] {
        assert_eq!(
            home_of(the_board().build(), anchor.clone()),
            None,
            "{anchor:?}"
        );
    }
}

/// The encounter deck draws only the Mythos draw's Confirm: an option
/// anchored to it has no home.
#[test]
fn an_option_on_the_encounter_deck_has_no_home() {
    assert_eq!(
        home_of(the_board().build(), OptionTarget::EncounterDeck),
        None
    );
}
