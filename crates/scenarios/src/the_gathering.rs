//! The Gathering (Night of the Zealot, scenario 1): its entry, its setup, its
//! endings and their text, its map and the symbol tokens of its reference card,
//! 01104.
//!
//! [`setup`] builds the **Act-1 board**. Only the Study (01111) is in play,
//! and the investigators start there. The Hallway, Attic, Cellar and Parlor are
//! set aside by code (`set_aside_cards`). They enter play through act 01108's
//! Forced on-advance reverse, which also places each investigator in the
//! Hallway and removes the Study. Their connections come from [`LAYOUT`],
//! wired as each room enters. The agenda doom and act clue thresholds are read
//! from the corpus.
//!
//! `resolve_symbol` implements 01104's Easy / Standard face. Its doc carries
//! the Hard / Expert face, which waits on difficulty selection.
//!
//! **The two terminal cards carry no resolution point here.** A resolution
//! point is a printed *effect* on a card's reverse, not a datum on the deck
//! entry (ADR 0013), so 01107's `(→R3)` and 01110's `(→R1)`/`(→R2)` live in
//! `cards::theyre_getting_out` and `cards::what_have_you_done`. Both are the
//! last card in their deck, which is the only thing that makes them terminal.
//! 01107's reverse branches on the current act, and 01110's offers its choice
//! to the lead investigator.
//!
//! [`resolution`] carries out the four endings the guide prints, and
//! `RESOLUTION_TEXTS` holds what it prints for each. `INTRODUCTION` is what it
//! prints before play.

use std::iter;

use card_dsl::card_data::{CardCode, CardKind};
use card_dsl::dsl::{self, IntExpr, InvestigatorTarget, TokenOutcome};
use cards::codes;
use cards::generated::traits::GHOUL;
use cards::impls::{
    ancient_evils, attic, cellar, crypt_chill, dissonant_voices, frozen_in_fear, grasping_hands,
    lita_chantler, obscuring_fog, parlor, rise_of_the_ghouls, rotting_remains, the_barrier,
    theyre_getting_out, trapped, what_have_you_done, whats_going_on,
};
use cards::night_of_the_zealot_log::{
    GHOUL_PRIEST_ALIVE, HOUSE_BURNED, HOUSE_STANDING, LITA_FORCED_TO_FIND_OTHERS,
};
use game_core::engine::{EngineOutcome, ResolutionCx, SetupCx};
use game_core::event::TraumaKind;
use game_core::scenario::{
    GuideLine, LocationLayout, MapCell, Passage, ResolutionId, ResolutionText, ScenarioEnding,
    ScenarioModule, SymbolCtx,
};
use game_core::state::{ChaosToken, InvestigatorId, Status};

use crate::Scenario;

/// The encounter-deck card codes for The Gathering, grouped by the six
/// encounter sets the campaign guide gathers
/// (`data/campaign-guides/night-of-the-zealot/the_gathering.md`: *"The
/// Gathering, Rats, Ghouls, Striking Fear, Ancient Evils, and Chilling
/// Cold"*). Listed by distinct code; each is pushed at its printed
/// corpus quantity. The set membership is hand-transcribed from the guide
/// because the *generated* corpus does not carry `encounter_code` — the
/// snapshot JSON does, one hop upstream; the pipeline drops it. TODO(#579):
/// ingest `encounter_code` so scenarios can derive per-set lists.
///
/// **Set-aside cards are absent by construction:** the Ghoul Priest
/// (`01116`) and Lita Chantler (`01117`) are set aside, and the scenario's
/// structural cards (reference `01104`, acts, agendas, locations) are not
/// encounter cards — none appear here.
const ENCOUNTER_DECK_CODES: &[CardCode] = &[
    // The Gathering (own set) — encounter enemies only (Ghoul Priest +
    // Lita are set aside).
    codes::FLESH_EATER,
    codes::ICY_GHOUL,
    // Rats
    codes::SWARM_OF_RATS,
    // Ghouls
    codes::GHOUL_MINION,
    codes::RAVENOUS_GHOUL,
    grasping_hands::CODE,
    // Striking Fear
    rotting_remains::CODE,
    frozen_in_fear::CODE,
    dissonant_voices::CODE,
    // Ancient Evils
    ancient_evils::CODE,
    // Chilling Cold
    crypt_chill::CODE,
    obscuring_fog::CODE,
];

/// Read an encounter card's printed quantity (how many copies the
/// encounter deck holds) from the corpus. Encounter cards are enemies or
/// treacheries; anything else here is a coding error in
/// [`ENCOUNTER_DECK_CODES`].
fn encounter_quantity(code: &CardCode) -> u8 {
    match cards::REGISTRY
        .metadata_for(code)
        .expect("encounter card in corpus")
        .kind
    {
        CardKind::Enemy { quantity, .. } | CardKind::Treachery { quantity, .. } => quantity,
        ref k => panic!("{code} is not an encounter card (enemy/treachery): {k:?}"),
    }
}

/// The Gathering's id.
pub const ID: &str = "the-gathering";

/// Number of Ghoul-trait enemies at the testing investigator's location.
fn ghoul_count_at_investigator_location(cx: &SymbolCtx) -> u8 {
    let Some(loc) = cx.investigator_location() else {
        return 0;
    };
    let n = cx
        .state()
        .enemies
        .values()
        .filter(|e| e.current_location == Some(loc) && cards::has_trait(&e.code, GHOUL))
        .count();
    u8::try_from(n).unwrap_or(u8::MAX)
}

/// 01104 The Gathering chaos-symbol effects — **Easy/Standard face only**
/// (`data/arkhamdb-snapshot/pack/core/core_encounter.json`):
///
/// > \[skull\] -X. X is the number of \[\[Ghoul\]\] enemies at your location.
/// > \[cultist\] -1. If you fail, take 1 horror.
/// > \[tablet\] -2. If there is a \[\[Ghoul\]\] enemy at your location, take 1 damage.
///
/// Each symbol is a [`TokenOutcome`]: the cultist's horror is its `on_fail`
/// part and the tablet's damage its `immediate` part, both plain
/// [`Effect::Deal`]s on the tester. The hook runs once at reveal, so the
/// tablet's Ghoul gate and the skull's X are decided then; every modifier is
/// an `IntExpr::Lit` computed at reveal. The Gathering's Standard bag has no
/// Elder Thing token.
///
/// TODO(#862): the Hard/Expert face is not modelled. Its text, from the same
/// snapshot entry's `back_text`:
///
/// > \[skull\] -2. If you fail, after this skill test, search the encounter deck and discard pile for a \[\[Ghoul\]\] enemy, and draw it. Shuffle the encounter deck.
/// > \[cultist\] Reveal another token. If you fail, take 2 horror.
/// > \[tablet\] -4. If there is a \[\[Ghoul\]\] enemy at your location, take 1 damage and 1 horror.
///
/// Difficulty selection gives this fn a difficulty parameter, and the
/// Hard/Expert cultist needs a token-re-draw shape `TokenOutcome` can't
/// express.
///
/// [`Effect::Deal`]: card_dsl::dsl::Effect::Deal
fn resolve_symbol(token: ChaosToken, cx: &SymbolCtx) -> TokenOutcome {
    let ghouls = ghoul_count_at_investigator_location(cx);
    match token {
        // TODO(#1138): the live-read candidate. X is frozen at reveal here; once
        // a `Quantity` can count the Ghouls at the tester's location, the
        // modifier becomes an unevaluated count that ST.5 reads live.
        ChaosToken::Skull => {
            TokenOutcome::modifier(IntExpr::Lit(-(i8::try_from(ghouls).unwrap_or(i8::MAX))))
        }
        ChaosToken::Cultist => TokenOutcome {
            on_fail: Some(dsl::deal_horror(InvestigatorTarget::You, 1u8)),
            ..TokenOutcome::modifier(IntExpr::Lit(-1))
        },
        ChaosToken::Tablet => TokenOutcome {
            immediate: (ghouls > 0).then(|| dsl::deal_damage(InvestigatorTarget::You, 1u8)),
            ..TokenOutcome::modifier(IntExpr::Lit(-2))
        },
        _ => TokenOutcome::default(),
    }
}

/// The Gathering's location layout: the Hallway (01112) is the hub, with the
/// Attic (01113), Cellar (01114) and Parlor (01115) as spokes.
///
/// Read from the connection symbols printed on the location cards — the pinned
/// snapshot carries no connection field, so the board's topology is the
/// scenario's to own (see [`LocationLayout`]).
///
/// The Study (01111) appears in no pair: Act 1 is *"trapped in the
/// Study"*, and the act's reverse removes it from the game when the rest
/// of the house arrives.
pub const LAYOUT: LocationLayout = &[
    (codes::HALLWAY, attic::CODE),
    (codes::HALLWAY, cellar::CODE),
    (codes::HALLWAY, parlor::CODE),
];

/// Where each location stands on the map. The Study sits isolated to the left;
/// the Hallway is the hub, with the Attic above, the Parlor below and the
/// Cellar to its right.
const MAP_CELLS: &[(CardCode, MapCell)] = &[
    (codes::STUDY, MapCell { col: 0, row: 1 }),
    (codes::HALLWAY, MapCell { col: 2, row: 1 }),
    (attic::CODE, MapCell { col: 2, row: 0 }),
    (cellar::CODE, MapCell { col: 3, row: 1 }),
    (parlor::CODE, MapCell { col: 2, row: 2 }),
];

/// Set The Gathering up, in the order the campaign guide prints.
///
/// The guide's *Setup* is in
/// `data/campaign-guides/night-of-the-zealot/the_gathering.md`. The agenda and
/// act decks come after it, as
/// `data/rules-reference/rules/Appendix_III_Setting_Up_The_Game.md` orders them.
///
/// # Panics
///
/// Panics if the card registry lacks one of The Gathering's cards. The scenario
/// and the pinned snapshot ship together, and
/// `the_board_is_set_up_after_the_mulligans_at_every_player_count` runs
/// this setup, which reads every one of them.
pub fn setup(cx: &mut SetupCx) -> EngineOutcome {
    // "Put the Study location into play. Set each other location aside, out of
    // play. Each investigator begins play in the Study."
    //
    // Act 1's reverse (cards::trapped) puts the four rooms into play.
    let study = cx.put_location_into_play(&codes::STUDY);
    for room in [codes::HALLWAY, attic::CODE, cellar::CODE, parlor::CODE] {
        cx.set_aside(&room);
    }
    cx.start_investigators_at(study);

    // "Set the Ghoul Priest and Lita Chantler cards aside, out of play."
    //
    // Act 2's reverse (cards::the_barrier) puts both into play.
    cx.set_aside(&codes::GHOUL_PRIEST);
    cx.set_aside(&lita_chantler::CODE);

    // "Shuffle the remainder of the encounter cards (from the previously
    // gathered encounter sets) to form the encounter deck."
    cx.add_to_encounter_deck(ENCOUNTER_DECK_CODES.iter().flat_map(|code| {
        let copies = usize::from(encounter_quantity(code));
        iter::repeat_n(code.clone(), copies)
    }));
    cx.shuffle_encounter_deck();

    // 01107 is terminal because it is last; its reverse branches on the current
    // act: (→R3) at acts 1-2, and no resolution point at act 3.
    cx.set_agenda_deck([
        whats_going_on::CODE,
        rise_of_the_ghouls::CODE,
        theyre_getting_out::CODE,
    ]);
    // 01110 advances when the Ghoul Priest is defeated, not by a clue spend, so
    // it carries no threshold. It is terminal because it is last.
    cx.set_act_deck([trapped::CODE, the_barrier::CODE, what_have_you_done::CODE]);
    EngineOutcome::Done
}

/// Carry out The Gathering's ending, in the order the campaign guide prints it.
///
/// The guide's endings are in
/// `data/campaign-guides/night-of-the-zealot/the_gathering.md`. `Rejected` for
/// a resolution it doesn't print.
///
/// The engine counts the victory display, so an ending lists only its bonuses.
/// Where the guide prints that an investigator *"earns the Lita Chantler card
/// and may include it in his or her deck"*, she is offered: the campaign asks
/// whether she is taken.
pub fn resolution(ending: ScenarioEnding, cx: &mut ResolutionCx) -> EngineOutcome {
    match ending {
        // "If no resolution was reached (each investigator resigned or was
        // defeated)"
        ScenarioEnding::NoResolution => {
            cx.record_note(HOUSE_STANDING);
            cx.record_note(GHOUL_PRIEST_ALIVE);
            cx.offer_card(lita_chantler::CODE, Some(cx.lead()));
            everyone_earns_bonus_experience(cx);
        }
        ScenarioEnding::Resolution(printed) => match printed.number() {
            1 => {
                cx.record_note(HOUSE_BURNED);
                cx.offer_card(lita_chantler::CODE, Some(cx.lead()));
                // "The lead investigator suffers 1 mental trauma from watching
                // his or her home become a smoldering ruin."
                cx.suffer_trauma(cx.lead(), TraumaKind::Mental, 1);
                everyone_earns_bonus_experience(cx);
            }
            2 => {
                cx.record_note(HOUSE_STANDING);
                // "The lead investigator earns 1 experience, as he or she
                // refuses to let the night’s events destroy his or her life."
                cx.adjust_experience(cx.lead(), 1);
                everyone_earns_bonus_experience(cx);
            }
            3 => {
                cx.record_note(LITA_FORCED_TO_FIND_OTHERS);
                cx.record_note(HOUSE_STANDING);
                cx.record_note(GHOUL_PRIEST_ALIVE);
                kill_everyone_who_has_not_resigned(cx);
                // "If the lead investigator was killed, choose an investigator
                // to earn the Lita Chantler card." They always were: only
                // someone still playing can advance agenda 01107, so the lead
                // has not resigned. The campaign has the group choose.
                cx.offer_card(lita_chantler::CODE, None);
            }
            _ => {
                return EngineOutcome::Rejected {
                    reason: format!("The Gathering prints no {printed}").into(),
                }
            }
        },
    }
    EngineOutcome::Done
}

/// Resolution 3's *"Each investigator who has not resigned is killed."* That
/// includes anyone defeated earlier in the scenario.
fn kill_everyone_who_has_not_resigned(cx: &mut ResolutionCx) {
    let killed: Vec<InvestigatorId> = cx
        .state()
        .investigators
        .values()
        .filter(|investigator| investigator.status != Status::Resigned)
        .map(|investigator| investigator.id)
        .collect();
    for investigator in killed {
        cx.kill_investigator(investigator);
    }
}

/// *"Each investigator earns 2 bonus experience as he or she gains insight into
/// the hidden world of the Mythos."* Everyone seated, resigned and defeated
/// alike.
fn everyone_earns_bonus_experience(cx: &mut ResolutionCx) {
    let everyone: Vec<InvestigatorId> = cx.state().investigators.keys().copied().collect();
    for investigator in everyone {
        cx.adjust_experience(investigator, 2);
    }
}

/// The introduction and Setup, verbatim from
/// `data/campaign-guides/night-of-the-zealot/the_gathering.md`, in its order.
/// The row of encounter-set icons and the sentence that points to it are left
/// out, by the rule on [`GuideLine`].
const INTRODUCTION: Passage = &[
    GuideLine::Heading("Part I: The Gathering"),
    GuideLine::Paragraph(
        "*You and your partners have been investigating strange events taking place in your home \
         city of Arkham, Massachusetts. Over the past few weeks, several townspeople have \
         mysteriously gone missing. Recently, their corpses turned up in the woods, savaged and \
         half-eaten. The police and newspapers have stated that wild animals are responsible, but \
         you believe there is something else going on. You are gathered together at the lead \
         investigator’s home to discuss these bizarre events.*",
    ),
    GuideLine::Heading("Setup"),
    GuideLine::Bullet(
        "Gather all cards from the following encounter sets: *The Gathering*, *Rats*, *Ghouls*, \
         *Striking Fear*, *Ancient Evils*, and *Chilling Cold*.",
    ),
    GuideLine::Bullet(
        "Put the Study location into play. Set each other location aside, out of play. Each \
         investigator begins play in the Study.",
    ),
    GuideLine::Bullet("Set the Ghoul Priest and Lita Chantler cards aside, out of play."),
    GuideLine::Bullet(
        "Shuffle the remainder of the encounter cards (from the previously gathered encounter \
         sets) to form the encounter deck.",
    ),
];

/// Printed under Resolution 2 and Resolution 3. The entry for no resolution
/// sets the full stop in italics too, so it has a line of its own.
const RECORD_HOUSE_STANDING: &str =
    "In your Campaign Log, record that *your house is still standing*.";

/// Printed under no resolution and Resolution 1.
const LEAD_EARNS_LITA: &str =
    "The lead investigator earns the Lita Chantler card and may include it in his or her deck. This \
     card does not count toward that investigator’s deck size.";

/// Printed under no resolution, Resolution 1 and Resolution 2.
const EVERYONE_EARNS_EXPERIENCE: &str =
    "Each investigator earns experience equal to the Victory X value of each card in the victory \
     display (remember to add eligible locations to the victory display). Each investigator earns 2 \
     bonus experience as he or she gains insight into the hidden world of the Mythos.";

/// The story and the instructions of each ending, verbatim from
/// `data/campaign-guides/night-of-the-zealot/the_gathering.md`, in its order.
const RESOLUTION_TEXTS: &[ResolutionText] = &[
    ResolutionText {
        ending: ScenarioEnding::NoResolution,
        heading: "If no resolution was reached (each investigator resigned or was defeated)",
        story: &[
            "*You barely manage to escape your house with your lives. The woman from your parlor \
             follows you out the front door, slamming it behind her. “You fools! See what you have \
             done?” She pushes a chair in front of the door, lodging it beneath the doorknob. “We \
             must get out of here. Come with me, and I will tell you what I know. We are the only \
             ones who can stop the threat that lurks beneath from being unleashed throughout the \
             city.” You’re in no state to argue. Nodding, you follow the woman as she runs from \
             your front porch out into the rainy street, toward Rivertown.*",
        ],
        instructions: &[
            "In your Campaign Log, record that *your house is still standing.*",
            "In your Campaign Log, record that *the Ghoul Priest is still alive.*",
            LEAD_EARNS_LITA,
            EVERYONE_EARNS_EXPERIENCE,
        ],
    },
    ResolutionText {
        ending: ScenarioEnding::Resolution(ResolutionId::new(1)),
        heading: "Resolution 1",
        story: &[
            "*You nod and allow the red-haired woman to set the walls and floor of your house \
             ablaze. The fire spreads quickly, and you run out the front door to avoid being \
             caught in the inferno. From the sidewalk, you watch as everything you own is consumed \
             by the flames. “Come with me,” the woman says. “You must be told of the threat that \
             lurks below. Alone, we are surely doomed…but together, we can stop it.”*",
        ],
        instructions: &[
            "In your Campaign Log, record that *your house has burned to the ground*.",
            LEAD_EARNS_LITA,
            "The lead investigator suffers 1 mental trauma from watching his or her home become a \
             smoldering ruin.",
            EVERYONE_EARNS_EXPERIENCE,
        ],
    },
    ResolutionText {
        ending: ScenarioEnding::Resolution(ResolutionId::new(2)),
        heading: "Resolution 2",
        story: &[
            "*You refuse to follow the overzealous woman’s order and kick her out of your home for \
             fear that she will set it ablaze without your permission. “Fools! You are making a \
             grave mistake!” she warns. “You do not understand the threat that lurks below…the \
             grave danger we are all in!” Still shaken by the night’s events, you decide to hear \
             the woman out. Perhaps she can shed some light on these bizarre events…but she \
             doesn’t seem to trust you very much.*",
        ],
        instructions: &[
            RECORD_HOUSE_STANDING,
            "The lead investigator earns 1 experience, as he or she refuses to let the night’s \
             events destroy his or her life.",
            EVERYONE_EARNS_EXPERIENCE,
        ],
    },
    ResolutionText {
        ending: ScenarioEnding::Resolution(ResolutionId::new(3)),
        heading: "Resolution 3",
        story: &[
            "*You run to the hallway to try to find a way to escape the house, but the burning-hot \
             barrier still blocks your path. Trapped, the horde of feral creatures that have \
             invaded your home close in, and you have nowhere to run.*",
        ],
        instructions: &[
            "In your Campaign Log, record that *Lita was forced to find others to help her cause*.",
            RECORD_HOUSE_STANDING,
            "In your Campaign Log, record that *the Ghoul Priest is still alive*.",
            "Each investigator who has not resigned is **killed**. If there are not enough \
             investigators to continue the campaign, the campaign is over and the players lose. \
             Otherwise, advance to the next scenario. (Each player whose investigator has been \
             killed must choose a new investigator from the pool of available investigators. Refer \
             to page 13 of the Rules Reference for the full rules on killed investigators.)",
            "If the lead investigator was **killed**, choose an investigator to earn the Lita \
             Chantler card. That investigator may include this card in his or her deck. It does \
             not count toward that investigator’s deck size.",
        ],
    },
];

/// The Gathering.
pub const SCENARIO: Scenario = Scenario {
    id: ID,
    name: "The Gathering",
    resolutions: 3,
    module: Some(&MODULE),
};

/// The [`ScenarioModule`] value for The Gathering.
const MODULE: ScenarioModule = ScenarioModule {
    resolve_symbol: Some(resolve_symbol),
    setup,
    resolution,
    layout: LAYOUT,
    map_cells: MAP_CELLS,
    introduction: |_| vec![INTRODUCTION],
    resolution_texts: RESOLUTION_TEXTS,
};

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use card_dsl::card_data::ClueValue;
    use game_core::creation::CreationInputs;
    use game_core::engine;
    use game_core::scenario::ScenarioId;
    use game_core::state::{GameState, InvestigatorRecord};
    use game_core::test_support::{
        roster_entry, start_keeping_hands, stock_inputs, test_inv, TEST_INV,
    };

    use super::*;
    use crate::night_of_the_zealot;

    /// The inputs that start The Gathering with the investigators `codes`.
    fn inputs(codes: impl IntoIterator<Item = CardCode>) -> CreationInputs {
        let roster = codes.into_iter().map(|code| roster_entry(code, vec![]));
        CreationInputs {
            scenario_id: ScenarioId::new(ID),
            campaign_record: night_of_the_zealot::CAMPAIGN.new_standard_record(),
            ..stock_inputs(roster.collect())
        }
    }

    /// The board as setup leaves it for one investigator, whose round 1 has
    /// just begun.
    fn set_up() -> GameState {
        start_keeping_hands(&inputs([TEST_INV.into()]), crate::TEST_REGISTRIES)
            .finish()
            .state
    }

    #[test]
    fn setup_reads_card_stats_from_corpus() {
        // The hardcoded literals are gone — these values now come from
        // cards::REGISTRY's metadata. Pinning them guards both the corpus
        // data and the reader helpers.
        let s = set_up();
        let (_, study) = s.locations.first_key_value().expect("the Study");
        assert_eq!(study.shroud, 2, "Study 01111 shroud");
        assert_eq!(
            study.printed_clues,
            ClueValue::PerInvestigator(2),
            "Study 01111 printed_clues"
        );
        assert_eq!(
            s.agenda_deck
                .iter()
                .map(|a| a.doom_threshold)
                .collect::<Vec<_>>(),
            [3, 7, 10],
            "agenda doom thresholds from corpus",
        );
        assert_eq!(
            s.act_deck[0].printed_clues,
            Some(ClueValue::PerInvestigator(2)),
            "act 01108 from corpus"
        );
        assert_eq!(
            s.act_deck[1].printed_clues,
            Some(ClueValue::PerInvestigator(3)),
            "act 01109 from corpus"
        );
    }

    #[test]
    fn setup_places_study_in_play_and_the_rest_set_aside_by_code() {
        let s = set_up();
        // In play: only the Study (Act-1 board).
        assert_eq!(s.locations.len(), 1);
        let (_, study) = s.locations.first_key_value().expect("the Study");
        assert_eq!(study.code, codes::STUDY);
        assert!(study.connections.is_empty(), "Study is isolated");
        // Set aside: the four rooms, the Ghoul Priest and Lita Chantler,
        // codes only. No LocationId is minted for a room until it enters play,
        // and no CardInstanceId for Lita until she is put into play.
        assert_eq!(
            s.set_aside_cards,
            [
                codes::HALLWAY,
                attic::CODE,
                cellar::CODE,
                parlor::CODE,
                codes::GHOUL_PRIEST,
                lita_chantler::CODE
            ],
        );
        assert_eq!(
            s.location_ids.peek(),
            1,
            "only the Study has minted an id at setup",
        );
    }

    #[test]
    fn layout_is_the_hallway_hub_and_its_three_spokes() {
        // The printed connection symbols: Hallway (01112) to each of the
        // Attic (01113), Cellar (01114) and Parlor (01115). The Study
        // (01111) is in no pair — it is removed from the game when the
        // rest of the house arrives.
        assert_eq!(
            LAYOUT,
            [
                (codes::HALLWAY, attic::CODE),
                (codes::HALLWAY, cellar::CODE),
                (codes::HALLWAY, parlor::CODE)
            ],
        );
        assert!(
            !LAYOUT
                .iter()
                .any(|(a, b)| *a == codes::STUDY || *b == codes::STUDY),
            "the Study connects to nothing",
        );
    }

    /// The Study stands alone on the left. The Hallway is the hub, with the
    /// Attic above it, the Parlor below and the Cellar to its right.
    #[test]
    fn the_map_is_the_hallway_hub_with_the_study_to_its_left() {
        let cell = |col, row| MapCell { col, row };
        assert_eq!(
            MODULE.map_cells,
            [
                (codes::STUDY, cell(0, 1)),
                (codes::HALLWAY, cell(2, 1)),
                (attic::CODE, cell(2, 0)),
                (cellar::CODE, cell(3, 1)),
                (parlor::CODE, cell(2, 2)),
            ],
        );
    }

    #[test]
    fn act_three_advances_on_objective_not_clues() {
        let s = set_up();
        assert_eq!(s.act_deck[2].code, what_have_you_done::CODE);
        assert_eq!(
            s.act_deck[2].printed_clues, None,
            "01110 advances on Ghoul-Priest-defeat, not clues"
        );
        assert_eq!(
            s.act_deck.len(),
            3,
            "01110 is terminal because it is last, not because it carries a flag"
        );
    }

    #[test]
    fn setup_seeds_act_and_agenda_decks_ending_in_their_terminal_cards() {
        let s = set_up();
        let act_codes: Vec<_> = s.act_deck.iter().map(|a| a.code.clone()).collect();
        assert_eq!(
            act_codes,
            [trapped::CODE, the_barrier::CODE, what_have_you_done::CODE]
        );
        assert_eq!(
            s.act_deck[0].printed_clues,
            Some(ClueValue::PerInvestigator(2))
        );
        assert_eq!(
            s.act_deck[1].printed_clues,
            Some(ClueValue::PerInvestigator(3))
        );
        // 01110 is last, which is the only thing that makes it terminal
        // (ADR 0013). Which resolution point its reverse reaches — the campaign
        // guide's Resolution 1, the house burning — is the card's own assertion,
        // in `cards::what_have_you_done`.

        let agenda_codes: Vec<_> = s.agenda_deck.iter().map(|a| a.code.clone()).collect();
        assert_eq!(
            agenda_codes,
            [
                whats_going_on::CODE,
                rise_of_the_ghouls::CODE,
                theyre_getting_out::CODE
            ]
        );
        assert_eq!(
            s.agenda_deck
                .iter()
                .map(|a| a.doom_threshold)
                .collect::<Vec<_>>(),
            [3, 7, 10]
        );
        // 01107 is last, and so terminal. Its reverse reaching the campaign
        // guide's Resolution 3 ("Trapped, the horde of feral creatures ...
        // close in") is asserted on the card, in `cards::theyre_getting_out`.
    }

    #[test]
    fn seating_gives_each_investigator_a_blank_entry() {
        let codes = [TEST_INV.into(), test_inv(2)];
        let seated = engine::start_game(&inputs(codes.clone()), crate::TEST_REGISTRIES)
            .expect("the game starts")
            .state;
        assert_eq!(
            seated.campaign_record().investigators(),
            &BTreeMap::from(codes.map(|code| (code, InvestigatorRecord::default()))),
        );
    }

    /// The encounter deck is the six gathered sets' enemy/treachery cards
    /// at their printed quantities, minus the set-aside Ghoul Priest and
    /// Lita.
    #[test]
    fn setup_assembles_encounter_deck_from_the_six_sets() {
        let state = set_up();
        let mut counts: BTreeMap<&CardCode, usize> = BTreeMap::new();
        for code in &state.encounter_deck {
            *counts.entry(code).or_default() += 1;
        }
        let expected = [
            (codes::FLESH_EATER, 1usize),
            (codes::ICY_GHOUL, 1), // The Gathering enemies (Flesh-Eater, Icy Ghoul)
            (codes::SWARM_OF_RATS, 3), // Rats
            (codes::GHOUL_MINION, 3),
            (codes::RAVENOUS_GHOUL, 1),
            (grasping_hands::CODE, 3), // Ghouls
            (rotting_remains::CODE, 3),
            (frozen_in_fear::CODE, 2),
            (dissonant_voices::CODE, 2), // Striking Fear
            (ancient_evils::CODE, 3),    // Ancient Evils
            (crypt_chill::CODE, 2),
            (obscuring_fog::CODE, 2), // Chilling Cold
        ];
        let mut total = 0;
        for (code, qty) in expected {
            assert_eq!(
                counts.get(&code).copied().unwrap_or(0),
                qty,
                "count of {code}"
            );
            total += qty;
        }
        assert_eq!(
            state.encounter_deck.len(),
            total,
            "no extra encounter cards"
        );
        // Set-aside cards are NOT shuffled into the encounter deck.
        assert!(
            !state.encounter_deck.contains(&codes::GHOUL_PRIEST),
            "Ghoul Priest (01116) is set aside",
        );
        assert!(
            !state.encounter_deck.contains(&lita_chantler::CODE),
            "Lita Chantler (01117) is set aside",
        );
    }
}
