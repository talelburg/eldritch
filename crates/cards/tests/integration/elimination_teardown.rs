//! Elimination teardown: an eliminated investigator stops driving
//! the engine — their in-flight skill test is abandoned rather than resolved
//! against the hand elimination drained, their threat area is emptied to the
//! right pile, and their enemy weakness stays in play until it leaves, when it
//! is removed from the game.
//!
//! Lives in `crates/cards/tests/` because every assertion needs real card
//! abilities (Grasping Hands' revelation, Cover Up's step-0 Forced) — `game-core`
//! can't reach the corpus by crate direction, and its test registry
//! resolves metadata for `TEST_INV` only. The threat area is routed by each
//! card's owner, not by its metadata.
//!
//! Elimination is reached through the **real** path (a lethal Grasping Hands
//! revelation, drawn at the Mythos phase's encounter draw);
//! `elimination::eliminate` stays `pub(super)`.
//!
//! ## Verified card text (`data/arkhamdb-snapshot`, 2026-07-17)
//!
//! **Grasping Hands (01162):** "<b>Revelation</b> - Test \[agility\] (3). For
//! each point you fail by, take 1 damage."
//! **Survival Instinct (01081):** "If this skill test is successful during an
//! evasion attempt, the evading investigator may immediately disengage from
//! each other enemy engaged with him or her, and may move to a connecting
//! location." One [agility] icon, so it is legally committable to Grasping
//! Hands' agility test (RR ST.2) while its ability stays inert — the
//! test fails, and this is a revelation rather than an evasion attempt.
//! **Cover Up (01007):** "<b>Revelation</b> - Put Cover Up into play in your
//! threat area, with 3 clues on it. […] <b>Forced</b> - When the game ends, if
//! there are any clues on Cover Up: You suffer 1 mental trauma."
//! **Dissonant Voices (01165):** "<b>Revelation</b> - Put Dissonant Voices into
//! play in your threat area. You cannot play assets or events. <b>Forced</b> -
//! At the end of the round: Discard Dissonant Voices."
//! **Stubborn Detective (01103):** "<b>Prey</b> - Bearer only.\nHunter.\nWhile
//! Stubborn Detective is at your location, treat your investigator as if his or
//! her printed text box were blank (except for [[Traits]])." Fight 3, health 2,
//! damage 1. Ruling (<https://arkhamdb.com/card/01103>): *"His static ability
//! affects each investigator in his location (not just the bearer)."*
//! **Roland Banks (01001):** "[elder_sign] effect: +1 for each clue on your
//! location." — how the blank is observed, as in `stubborn_detective.rs`.
//! Health 9, sanity 5.
//! **Ghoul Priest (01116):** "<b>Prey</b> - Highest \[combat\].\nHunter.
//! Retaliate." Damage 2, horror 2.
//! **Daisy Walker (01002):** health 5; the Detective's bearer here.

use card_dsl::card_data::CardCode;
use cards::impls::{
    cover_up, daisy_walker, dissonant_voices, emergency_cache, grasping_hands, roland_banks,
    stubborn_detective, survival_instinct,
};
use cards::{codes, TEST_REGISTRIES};
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{ApplyResult, EngineOutcome, InputKind, OptionTarget};
use game_core::event::{Event, TraumaKind};
use game_core::state::{
    CampaignRecord, CardInPlay, ChaosBag, ChaosToken, Difficulty, DiscardPile, EliminationCause,
    EnemyId, GameState, GameStateBuilder, InvestigatorFate, InvestigatorId, InvestigatorRecord,
    LocationId, MythosPhaseFrame, MythosResume, Owner, Phase, SkillKind, Status, Zone,
};
use game_core::test_support::{
    self, clues, enemy, location, seat, AnyKind, BoardLookup as _, Seat, TestSession,
};
use game_core::{assert_event, assert_event_count, assert_event_sequence, assert_no_event};

/// Threat-area cards with an owner and no weakness flag: they model the
/// primitive — a card's owner, read on its own — rather than a printed card
/// (ADR 0016), so the routing under test cannot be the weakness flag's.
const OWNED_THREAT: &str = "_owned_threat_card";
const OTHERS_THREAT: &str = "_others_threat_card";
/// A card in the eliminated investigator's play area, which they own.
const OWNED_ASSET: &str = "_owned_asset";

const INV: InvestigatorId = InvestigatorId(1);
const SURVIVOR: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(20);
const ELSEWHERE: LocationId = LocationId(21);
const PRIEST: EnemyId = EnemyId(100);

/// The test investigator (8 health) at the location with `damage` already on
/// it, holding `hand`.
fn hurt(damage: u8, hand: &[CardCode]) -> Seat {
    seat(1).at(HERE).harm(damage, 0).hand(hand.iter().cloned())
}

/// [`hurt`] with `threat` (code, clues) in the threat area. Cover Up is a
/// weakness, so its bearer owns it; Dissonant Voices is an encounter card, the
/// encounter deck's.
fn hurt_with_threat(damage: u8, threat: &[(CardCode, u8)]) -> Seat {
    hurt(damage, &[]).threat_area(threat.iter().map(|(code, n)| (code.clone(), clues(*n))))
}

/// Mythos step 1.4 with investigator 1 to draw, and Grasping Hands on top of
/// the encounter deck with a rigged `Numeric(-2)` token, so `reveal_committing`
/// puts `investigator` through an Agility(3) test they fail by 2 — or by 1 when
/// Survival Instinct's single [agility] icon is committed. With `survivor`, a
/// second, healthy investigator stands at another location, so investigator
/// 1's death eliminates *him* without ending the scenario; the survivor (who
/// has drawn already) keeps the game running and holds a spare deck card for
/// Upkeep step 4.4's draw.
fn drawing_grasping_hands(investigator: impl Into<Seat<AnyKind>>, survivor: bool) -> GameState {
    grasping_hands_board(investigator, survivor).build()
}

/// The board [`drawing_grasping_hands`] builds, for a test that stages more on it.
fn grasping_hands_board(
    investigator: impl Into<Seat<AnyKind>>,
    survivor: bool,
) -> GameStateBuilder {
    let builder = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(investigator);
    let builder = if survivor {
        builder
            .with_location(location(ELSEWHERE))
            .with_seat(seat(2).at(ELSEWHERE).deck([emergency_cache::CODE]))
    } else {
        builder
    };
    builder
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([INV])
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(-2)]))
        .with_encounter_deck([grasping_hands::CODE])
}

/// Draw the top encounter card for investigator 1, committing `commit` at the
/// revelation's skill-test window, and play on to the next rest.
fn reveal_committing(state: GameState, commit: &[CardCode]) -> TestSession {
    TestSession::new(state, TEST_REGISTRIES)
        .confirm()
        .commit(commit)
}

/// [`reveal_committing`], ended: the commit step's state, events and outcome.
fn revealed(state: GameState, commit: &[CardCode]) -> ApplyResult {
    reveal_committing(state, commit).finish()
}

/// Regression for #564: a tester eliminated mid-skill-test abandons the test
/// rather than resolving it against the hand elimination drained.
#[test]
fn tester_eliminated_mid_test_abandons_the_test_without_panicking() {
    // Agility 3 + Numeric(-2) + 1 committed [agility] icon = 2 vs difficulty 3 →
    // fail by 1 → 1 damage. 7/8 damage → lethal → elimination drains the hand while the
    // SkillTest frame is still live at ApplyResults / the teardown discard.
    let r = revealed(
        drawing_grasping_hands(hurt(7, &[survival_instinct::CODE]), false),
        &[survival_instinct::CODE],
    );

    assert_eq!(r.outcome, EngineOutcome::Done, "test abandoned cleanly");

    let inv = &r.state.investigators[&INV];
    assert_eq!(
        inv.status,
        Status::Defeated,
        "lethal damage eliminated the investigator"
    );

    // RR p.10 step 1: the committed card is in limbo on the SkillTest frame,
    // which `run_elimination_steps`' frame walk sweeps alongside
    // in-progress plays — so it is removed from the game, NOT discarded by the
    // skill-test teardown. Deleting that sweep arm turns this assertion red.
    assert!(inv.hand.is_empty(), "hand drained by elimination");
    assert!(
        inv.discard.is_empty(),
        "committed card must not be discarded after elimination; discard = {:?}",
        inv.discard
    );
    assert!(
        inv.removed_from_game.contains(&survival_instinct::CODE),
        "committed card removed from game; removed = {:?}",
        inv.removed_from_game
    );

    // The frame is gone and the test closed exactly once.
    assert!(
        !r.state.has_skill_test_in_flight(),
        "SkillTest frame torn down"
    );
    assert_event_count!(r.events, 1, Event::SkillTestEnded { .. });
}

#[test]
fn surviving_tester_still_discards_committed_cards() {
    // Control: same board, no preloaded damage → 1 damage is survivable → the
    // normal teardown runs and the committed card goes to the discard.
    let r = revealed(
        drawing_grasping_hands(hurt(0, &[survival_instinct::CODE]), false),
        &[survival_instinct::CODE],
    );

    let inv = &r.state.investigators[&INV];
    assert_eq!(inv.status, Status::Active, "1 damage is not lethal at 0/8");
    assert!(
        inv.discard.contains(&survival_instinct::CODE),
        "surviving tester discards committed cards; discard = {:?}",
        inv.discard
    );
    assert_event_count!(r.events, 1, Event::SkillTestEnded { .. });
}

#[test]
fn elimination_removes_a_player_owned_weakness_from_the_game() {
    // RR p.10 step 1 + the design's reading: Cover Up is owned by the eliminated investigator, whose
    // discard pile step 1 just removed from the game — so "the appropriate
    // discard pile" no longer exists and the card is removed.
    let r = revealed(
        drawing_grasping_hands(hurt_with_threat(7, &[(cover_up::CODE, 3)]), false),
        &[],
    );

    let inv = &r.state.investigators[&INV];
    assert_eq!(inv.status, Status::Defeated);
    assert!(inv.threat_area.is_empty(), "threat area drained");
    assert!(
        inv.removed_from_game.contains(&cover_up::CODE),
        "player-owned weakness removed from game; removed = {:?}",
        inv.removed_from_game
    );
    assert!(
        !r.state.encounter_discard.contains(&cover_up::CODE),
        "a player-owned weakness must NOT go to the encounter discard"
    );
}

#[test]
fn elimination_discards_an_encounter_treachery_to_the_encounter_discard() {
    // RR p.10 step 4: Dissonant Voices is owned by the encounter deck, so the
    // investigator's elimination must not remove it from the game.
    let r = revealed(
        drawing_grasping_hands(hurt_with_threat(7, &[(dissonant_voices::CODE, 0)]), false),
        &[],
    );

    let inv = &r.state.investigators[&INV];
    assert_eq!(inv.status, Status::Defeated);
    assert!(inv.threat_area.is_empty(), "threat area drained");
    assert!(
        r.state.encounter_discard.contains(&dissonant_voices::CODE),
        "encounter treachery goes to the encounter discard; discard = {:?}",
        r.state.encounter_discard
    );
    assert!(
        !inv.removed_from_game.contains(&dissonant_voices::CODE),
        "an encounter card must NOT be removed from the game by an \
         investigator's elimination"
    );
    assert_event!(r.events, Event::CardDiscarded { code, from: Zone::ThreatArea, to: DiscardPile::Encounter }
        if *code == dissonant_voices::CODE);
}

#[test]
fn elimination_routes_a_mixed_threat_area_both_ways() {
    let r = revealed(
        drawing_grasping_hands(
            hurt_with_threat(7, &[(cover_up::CODE, 3), (dissonant_voices::CODE, 0)]),
            false,
        ),
        &[],
    );

    let inv = &r.state.investigators[&INV];
    assert!(inv.threat_area.is_empty(), "threat area fully drained");
    assert!(inv.removed_from_game.contains(&cover_up::CODE));
    assert!(r.state.encounter_discard.contains(&dissonant_voices::CODE));
}

/// Regression for #638: an eliminated investigator's weakness fires its "when
/// the game ends" ability before it is removed from the game.
#[test]
fn eliminated_investigator_fires_cover_ups_game_end_trauma() {
    // Rules Reference p.10 Elimination **step 0**:
    //
    // > For the purpose of resolving weakness cards, the game has ended for the
    // > eliminated investigator. Trigger any "when the game ends" abilities on
    // > each weakness the eliminated investigator owns that is in play. Then,
    // > remove those weaknesses from the game.
    //
    // and Cover Up's own ruling, <https://arkhamdb.com/card/01007>: "If Roland
    // is eliminated (by being defeated or taking a resign action) while Cover Up
    // is in play, Cover Up's Forced effect triggers, as per the FAQ [V1.0,
    // section 'Rulebook errata', topic "Elimination"]."
    //
    // Step 1 read without step 0 would say the eliminated investigator's Cover
    // Up does not fire; step 0 exists precisely to carve weaknesses out of it.
    //
    // This is also the guard for the **step-0 predicate**. `EliminationGameEnd`
    // is a coordinator-owned bare milestone alongside `GameEnd`, and Cover Up
    // declares its trauma in the `when` cell; a `has_weakness_game_end_ability`
    // that scanned one hardcoded cell would find nothing, skip step 0, and let
    // steps 1–6 remove Cover Up without ever
    // firing it — a silent drop with no reject to show for it. This test and
    // the multiplayer one below catch it.
    let r = revealed(
        drawing_grasping_hands(hurt_with_threat(7, &[(cover_up::CODE, 3)]), false),
        &[],
    );

    assert_event!(r.events, Event::TraumaSuffered {
        investigator, kind: TraumaKind::Mental, amount: 1
    } if *investigator == INV);
    // Exactly once. Solo, so the death also latches NoResolution and the
    // ordinary scenario-end `GameEnd` scan runs — it must not fire this a second
    // time (Cover Up has left play by then, and that scan skips non-Active
    // investigators anyway).
    assert_event_count!(
        r.events,
        1,
        Event::TraumaSuffered {
            kind: TraumaKind::Mental,
            ..
        }
    );
    // The scenario-end GameEnd path must still have run, so the exactly-once
    // assertion above is not vacuous.
    assert_event!(r.events, Event::ScenarioResolved { .. });

    // Step 0's tail — "Then, remove those weaknesses from the game" — still runs.
    let inv = &r.state.investigators[&INV];
    assert!(inv.threat_area.is_empty(), "threat area drained");
    assert!(inv.removed_from_game.contains(&cover_up::CODE));
}

/// Each rule applies by itself: Roland's defeat by damage gives its physical
/// trauma (`glossary/Defeat.md`) as he is defeated, then Cover Up's *"You suffer
/// 1 mental trauma"* its own at elimination step 0.
#[test]
fn roland_defeated_by_damage_with_clues_on_cover_up_has_one_trauma_of_each_kind() {
    // 8 of his 9 health, and a test failed by at least 1.
    let roland = seat(1)
        .as_card(roland_banks::CODE)
        .at(HERE)
        .harm(8, 0)
        .threat_area([(cover_up::CODE, clues(3))]);
    let r = revealed(drawing_grasping_hands(roland, false), &[]);

    let recorded = &r.state.campaign_record().investigators()[&roland_banks::CODE];
    assert_eq!((recorded.physical_trauma, recorded.mental_trauma), (1, 1));
    assert_event_count!(r.events, 2, Event::TraumaSuffered { .. });
    assert_event_sequence!(
        r.events,
        Event::InvestigatorEliminated {
            investigator: INV,
            cause: EliminationCause::Damage
        },
        Event::TraumaSuffered {
            investigator: INV,
            kind: TraumaKind::Physical,
            amount: 1
        },
        Event::TraumaSuffered {
            investigator: INV,
            kind: TraumaKind::Mental,
            amount: 1
        },
        Event::CardRemovedFromGame { code, .. } if *code == cover_up::CODE,
    );
}

/// Roland at 7 of 9 damage and 3 of 5 horror, engaged with the Ghoul Priest,
/// which hits him for 2 and 2 as he moves away. He has 3 mental trauma already,
/// and clues on Cover Up. `glossary/Campaign_Play.md`: defeated by both at once,
/// *"he or she chooses which type of trauma to suffer."* The choice comes first,
/// then Cover Up's *"You suffer 1 mental trauma"*, then his cards leave play.
#[test]
fn roland_defeated_both_ways_chooses_a_trauma_before_cover_up_resolves() {
    let asked = || {
        GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_location(location(HERE).connections([ELSEWHERE]))
            .with_location(location(ELSEWHERE))
            .with_seat(
                seat(1)
                    .as_card(roland_banks::CODE)
                    .at(HERE)
                    .harm(7, 3)
                    .threat_area([(cover_up::CODE, clues(3))]),
            )
            .with_enemy(enemy(PRIEST).as_card(codes::GHOUL_PRIEST).engaged_with(INV))
            .with_campaign_record(
                CampaignRecord::new(
                    Difficulty::Standard,
                    ChaosBag::new([ChaosToken::Numeric(0)]),
                )
                .with_investigator(
                    roland_banks::CODE,
                    InvestigatorRecord {
                        mental_trauma: 3,
                        ..InvestigatorRecord::default()
                    },
                ),
            )
            .open_turn(INV)
            .session()
            .take(&TurnAction::Move {
                investigator: INV,
                destination: ELSEWHERE,
            })
    };

    // Chosen, then Cover Up's: 1 physical and 3 + 1 mental, or 3 + 1 + 1
    // mental, which is all 5 of his sanity.
    for (option, kind, trauma, fate) in [
        (0, TraumaKind::Physical, (1, 4), InvestigatorFate::Alive),
        (1, TraumaKind::Mental, (0, 5), InvestigatorFate::Insane),
    ] {
        let session = asked();
        assert_eq!(
            session.offered_labels(),
            ["1 physical trauma (1 of 9)", "1 mental trauma (4 of 5)"]
        );
        let cover_up = session.state().card_in_play(INV, cover_up::CODE);
        assert_eq!(cover_up.clues, 3, "Cover Up waits for the answer");

        let session = session.pick_nth(option);
        let recorded = &session.state().campaign_record().investigators()[&roland_banks::CODE];
        assert_eq!((recorded.physical_trauma, recorded.mental_trauma), trauma);
        assert_eq!(recorded.fate, fate);
        assert_event_count!(session.events(), 2, Event::TraumaSuffered { .. });
        assert_event_sequence!(
            session.events(),
            Event::InvestigatorEliminated {
                investigator: INV,
                cause: EliminationCause::DamageAndHorror
            },
            Event::TraumaSuffered { investigator: INV, kind: chosen, amount: 1 }
                if *chosen == kind,
            Event::TraumaSuffered {
                investigator: INV,
                kind: TraumaKind::Mental,
                amount: 1
            },
            Event::CardRemovedFromGame { code, .. } if *code == cover_up::CODE,
        );
    }
}

/// Regression for #638: in multiplayer, the eliminated investigator's Cover Up
/// fires its trauma while the scenario continues.
#[test]
fn cover_ups_trauma_fires_on_elimination_while_the_scenario_continues() {
    // The multiplayer half: the scenario does *not* end, so
    // the ordinary `GameEnd` path never runs at all — the trauma can only come
    // from Elimination step 0. RR p.10: "For the purpose of resolving weakness
    // cards, the game has ended for the eliminated investigator."
    let r = revealed(
        drawing_grasping_hands(hurt_with_threat(7, &[(cover_up::CODE, 3)]), true),
        &[],
    );

    assert_eq!(r.state.investigators[&INV].status, Status::Defeated);
    assert_eq!(
        r.state.investigators[&SURVIVOR].status,
        Status::Active,
        "the survivor keeps the scenario running",
    );
    assert_no_event!(r.events, Event::AllInvestigatorsEliminated);
    assert_no_event!(r.events, Event::ScenarioResolved { .. });

    assert_event!(r.events, Event::TraumaSuffered {
        investigator, kind: TraumaKind::Mental, amount: 1
    } if *investigator == INV);
}

#[test]
fn eliminated_investigator_with_a_clueless_cover_up_suffers_no_mental_trauma() {
    // The Forced's own condition: "if there are any clues on Cover Up". With no
    // clues the ability does not *initiate* at all — RR p.2, "Forced
    // Abilities": *"If a forced ability does not have the potential to change
    // the game state, the ability does not initiate."* Step 0 scans it and
    // collects nothing. The control that keeps the test above honest about
    // *why* the trauma landed.
    let r = revealed(
        drawing_grasping_hands(hurt_with_threat(7, &[(cover_up::CODE, 0)]), false),
        &[],
    );

    assert_eq!(
        r.state.investigators[&INV].status,
        Status::Defeated,
        "the elimination still happened",
    );
    assert_no_event!(
        r.events,
        Event::TraumaSuffered {
            kind: TraumaKind::Mental,
            ..
        }
    );
}

/// Regression for #786: on the elimination path, a clueless Cover Up raises no
/// forced acknowledge.
#[test]
fn interactive_elimination_with_a_clueless_cover_up_raises_no_acknowledge() {
    // RR p.10 Elimination step 0 scans the same `EventPattern::GameEnd`
    // declaration as the game's end, so the initiation gate must hold there
    // too: with no clues the Forced does not initiate, and the acknowledge
    // `interactive_acknowledge` would otherwise raise never appears.
    let state = grasping_hands_board(hurt_with_threat(7, &[(cover_up::CODE, 0)]), false)
        .with_interactive_acknowledge(true)
        .build();

    // Two unrelated prompts on the way: `interactive_acknowledge` also pauses
    // on the drawn card, before its revelation, and on the skill-test result,
    // before the damage lands.
    let acknowledging = TestSession::new(state, TEST_REGISTRIES)
        .confirm()
        .pick(OptionTarget::DrawnEncounterCard)
        .commit(&[]);
    assert_eq!(
        acknowledging.prompt().kind,
        InputKind::Confirm,
        "the skill-test result acknowledge: {:?}",
        acknowledging.prompt(),
    );
    let session = acknowledging.confirm();

    assert_eq!(
        session.state().investigators[&INV].status,
        Status::Defeated,
        "the elimination still happened",
    );
    assert_no_event!(
        session.events(),
        Event::TraumaSuffered {
            kind: TraumaKind::Mental,
            ..
        }
    );
    // The session stops at the first prompt nothing answers, so a raised
    // acknowledge would be where it rests. It rests at the game's end instead:
    // no prompt at all followed the elimination.
    let r = session.finish();
    assert_eq!(
        r.outcome,
        EngineOutcome::Done,
        "no forced acknowledge for a clueless Cover Up",
    );
}

/// Regression for #567: a round-end forced does not fire for an eliminated
/// investigator.
#[test]
fn eliminated_investigator_fires_no_further_round_end_forced() {
    // Dissonant Voices' Forced ("At the end of the round:
    // Discard Dissonant Voices") must not fire again for a dead investigator —
    // step 4 already discarded it. The survivor keeps the game running, so the
    // round really ends: their turn is the round's last.
    let eliminated = reveal_committing(
        drawing_grasping_hands(hurt_with_threat(7, &[(dissonant_voices::CODE, 0)]), true),
        &[],
    );
    assert_eq!(
        eliminated.state().investigators[&INV].status,
        Status::Defeated
    );
    let before = eliminated.state().encounter_discard.clone();
    let seen = eliminated.events().len();

    let session = eliminated.take(&TurnAction::EndTurn);
    let round_end = &session.events()[seen..];

    // The round really ended, so the no-op below cannot pass on a drive that
    // never got there: play is at the next round's encounter draw.
    assert_event!(
        round_end,
        Event::PhaseEnded {
            phase: Phase::Upkeep
        }
    );
    session.assert_at_encounter_draw();
    assert_eq!(
        session.state().encounter_discard,
        before,
        "no further round-end forced for a dead investigator"
    );
    assert_no_event!(round_end, Event::CardDiscarded { .. });
}

#[test]
fn elimination_does_not_drain_the_investigator_card() {
    // The premise of the Status filter: `investigator_card` is a
    // non-Option field carrying identity + harm and is read by
    // max_health(), so elimination cannot drain it. Without the filter it would
    // keep contributing GameEnd/RoundEnded forced candidates for a dead
    // investigator. No in-scope investigator card carries such a forced
    // (Roland's is a reaction), so the filter has no observable test today —
    // this pins the premise that makes it necessary.
    let r = revealed(drawing_grasping_hands(hurt(7, &[]), false), &[]);

    let inv = &r.state.investigators[&INV];
    assert_eq!(inv.status, Status::Defeated);
    assert_eq!(
        inv.investigator_card.code.as_str(),
        test_support::TEST_INV,
        "the investigator card survives elimination — the premise of the \
         Status filter on the RoundEnded/GameEnd scans",
    );
}

/// Regression for #564: the elimination interleaving drives without panicking,
/// and replays to an identical final state.
#[test]
fn the_elimination_interleaving_replays_bit_for_bit() {
    // Deterministic re-drive: driving the same action sequence twice from an
    // identical initial state must land on an identical final state — the
    // property the persisted action log depends on. (This mirrors the
    // repo's `deck_shuffle_is_deterministic_across_replay` idiom — two seeded
    // runs compared — rather than re-applying a recorded `Vec<Action>`; with the
    // single rigged chaos token no RNG divergence is possible either way.)
    let run = || {
        reveal_committing(
            drawing_grasping_hands(
                hurt(7, &[survival_instinct::CODE]).threat_area([(cover_up::CODE, clues(3))]),
                false,
            ),
            &[survival_instinct::CODE],
        )
    };
    let first = run();
    let second = run();

    assert_eq!(
        first.state(),
        second.state(),
        "the elimination interleaving must replay bit-for-bit"
    );
    assert_eq!(
        first.events(),
        second.events(),
        "events replay identically too"
    );
    assert_eq!(first.finish().outcome, EngineOutcome::Done);
}

/// Put `code`, owned by `owner`, into investigator 1's threat area. A seat
/// gives a threat-area card the owner its printed card names; these probes
/// print nothing and need a chosen owner, so they are placed on the built
/// state, with an id minted from its counter.
fn into_threat_area(state: &mut GameState, code: &str, owner: InvestigatorId) {
    let id = state.card_instance_ids.mint();
    state
        .investigators
        .get_mut(&INV)
        .expect("investigator 1")
        .threat_area
        .push(CardInPlay::enter_play(
            CardCode::new(code),
            id,
            Owner::Investigator(owner),
        ));
}

#[test]
fn elimination_partitions_the_threat_area_by_owner() {
    // RR p.10 Elimination, step 1: *"The cards he or she controls in play and
    // all of the cards in his or her out-of-play areas (such as hand, deck,
    // discard pile) are removed from the game."* and step 4: *"All other cards
    // in the eliminated investigator's threat area are placed in the
    // appropriate discard pile."* — which is the card's owner's
    // (`glossary/Discard_Piles.md`: *"Any time a card is discarded, it is placed
    // faceup on top of its owner's discard pile."*).
    //
    // So a threat-area card the eliminated investigator owns leaves at step 1,
    // weakness or not, and one another investigator owns is discarded at step 4
    // to that investigator's pile — not the encounter discard.
    let mut state = drawing_grasping_hands(hurt(7, &[]), true);
    into_threat_area(&mut state, OWNED_THREAT, INV);
    into_threat_area(&mut state, OTHERS_THREAT, SURVIVOR);
    let r = revealed(state, &[]);

    let eliminated = &r.state.investigators[&INV];
    assert_eq!(eliminated.status, Status::Defeated);
    assert!(eliminated.threat_area.is_empty(), "threat area drained");
    assert!(
        eliminated
            .removed_from_game
            .iter()
            .any(|c| c.as_str() == OWNED_THREAT),
        "their own card is removed from the game at step 1; removed = {:?}",
        eliminated.removed_from_game
    );
    assert_eq!(
        r.state.investigators[&SURVIVOR].discard,
        vec![CardCode::new(OTHERS_THREAT)],
        "another investigator's card goes to its owner's discard at step 4"
    );
    assert!(
        !r.state
            .encounter_discard
            .iter()
            .any(|c| [OWNED_THREAT, OTHERS_THREAT].contains(&c.as_str())),
        "neither is the encounter deck's; encounter discard = {:?}",
        r.state.encounter_discard
    );
    assert_event!(r.events, Event::CardRemovedFromGame { code, from: Zone::ThreatArea }
        if code.as_str() == OWNED_THREAT);
    assert_event!(r.events, Event::CardDiscarded {
        code,
        from: Zone::ThreatArea,
        to: DiscardPile::Investigator(to),
    } if code.as_str() == OTHERS_THREAT && *to == SURVIVOR);
}

#[test]
fn elimination_step_one_emits_one_removal_event_per_card_in_play() {
    // RR p.10 step 1 removes the cards in play *and* the out-of-play areas, but
    // only a card leaving play is an event: one `CardRemovedFromGame` per card
    // in play, naming the zone it left, and none for the hand, deck or discard.
    let mut state = drawing_grasping_hands(
        hurt(7, &["filler1".into()])
            .in_play([OWNED_ASSET])
            .deck(["filler2", "filler3"])
            .discard(["filler4"]),
        false,
    );
    into_threat_area(&mut state, OWNED_THREAT, INV);
    let r = revealed(state, &[]);

    let inv = &r.state.investigators[&INV];
    assert_eq!(inv.status, Status::Defeated);
    for code in [
        OWNED_ASSET,
        OWNED_THREAT,
        "filler1",
        "filler2",
        "filler3",
        "filler4",
    ] {
        assert!(
            inv.removed_from_game.iter().any(|c| c.as_str() == code),
            "{code} removed from the game; removed = {:?}",
            inv.removed_from_game
        );
    }
    assert_event!(r.events, Event::CardRemovedFromGame { code, from: Zone::InPlay }
        if code.as_str() == OWNED_ASSET);
    assert_event!(r.events, Event::CardRemovedFromGame { code, from: Zone::ThreatArea }
        if code.as_str() == OWNED_THREAT);
    assert_event_count!(r.events, 2, Event::CardRemovedFromGame { .. });
}

// ---- an eliminated investigator's enemy weakness -------------------------
//
// `glossary/Elimination.md` step 1: *"Any card that player owns but does not
// control that is in play remains in play, but if that card leaves play it is
// removed from the game."*

const DETECTIVE: EnemyId = EnemyId(50);
/// The Detective's bearer, eliminated by his attack of opportunity.
const BEARER: InvestigatorId = InvestigatorId(1);
/// Roland, who survives at the same location.
const ROLAND_ID: InvestigatorId = InvestigatorId(2);

/// Daisy (one damage from defeat) and Roland in the Hallway, two clues on it,
/// with Daisy's Stubborn Detective ready and engaged with her, `detective_damage`
/// already on him. Daisy draws, provoking his lethal attack of opportunity, and
/// the turn passes to Roland.
fn daisy_eliminated_beside_her_detective(token: ChaosToken, detective_damage: u8) -> TestSession {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).clues(2))
        .with_seat(
            seat(BEARER.0)
                .as_card(daisy_walker::CODE)
                .at(HERE)
                .harm(4, 0)
                .deck(["filler1"]),
        )
        .with_seat(seat(ROLAND_ID.0).as_card(roland_banks::CODE).at(HERE))
        .with_enemy(
            enemy(DETECTIVE)
                .as_card(stubborn_detective::CODE)
                .owner(Owner::Investigator(BEARER))
                .at(HERE)
                .damage(detective_damage)
                .engaged_with(BEARER),
        )
        .with_chaos_bag(ChaosBag::new([token]))
        .open_turn(BEARER)
        .session()
        .take(&TurnAction::Draw {
            investigator: BEARER,
        });
    assert_eq!(
        session.state().investigators[&BEARER].status,
        Status::Defeated
    );
    session.assert_at_turn_menu(ROLAND_ID);
    session
}

/// **The enemy weakness stays in play, unengaged, and still blanks.** Step 1
/// leaves a card the eliminated investigator owns but does not control in play,
/// step 3 disengages it, and with his bearer gone he engages no one. Roland's
/// elder sign would be `+2` for the Hallway's two clues; blanked, the
/// Willpower (3) test succeeds by 0.
#[test]
fn an_eliminated_bearers_enemy_weakness_stays_in_play_unengaged() {
    let session = daisy_eliminated_beside_her_detective(ChaosToken::ElderSign, 0);

    let detective = &session.state().enemies[&DETECTIVE];
    assert_eq!(detective.current_location, Some(HERE));
    assert_eq!(session.state().engaged_investigator(detective.id), None);

    let session = session
        .test_skill(ROLAND_ID, SkillKind::Willpower, 3)
        .commit(&[]);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 0, .. }
    );
}

/// Regression for #1132: **defeated later, he is removed from the game**, into his eliminated
/// bearer's own removed-from-game pile, with one `CardRemovedFromGame` — never
/// into her discard pile, which step 1 has already removed from the game.
#[test]
fn an_eliminated_bearers_enemy_weakness_is_removed_from_the_game_when_defeated() {
    let session = daisy_eliminated_beside_her_detective(ChaosToken::Numeric(0), 1);
    let session = session
        .take(&TurnAction::Fight {
            investigator: ROLAND_ID,
            enemy: DETECTIVE,
        })
        .commit(&[]);

    assert!(!session.state().enemies.contains_key(&DETECTIVE));
    let daisy = &session.state().investigators[&BEARER];
    assert!(
        daisy.removed_from_game.contains(&stubborn_detective::CODE),
        "removed = {:?}",
        daisy.removed_from_game
    );
    assert!(daisy.discard.is_empty(), "discard = {:?}", daisy.discard);
    assert_event_count!(
        session.events(),
        1,
        Event::CardRemovedFromGame { code, from: Zone::Enemy }
            if *code == stubborn_detective::CODE
    );
    assert_no_event!(
        session.events(),
        Event::CardDiscarded { code, .. } if *code == stubborn_detective::CODE
    );
}
