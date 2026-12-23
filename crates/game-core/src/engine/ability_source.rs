//! Reachability: which [`AbilitySource`]s a given investigator may use an
//! ability from.
//!
//! The Rules Reference answers this once for `[free]`, `[reaction]` and
//! `[action]` abilities alike — `glossary/Triggered_Abilities.md`'s four
//! bullets, quoted on [`AbilitySource`]. This module is the engine's single
//! answer to them, so its three consumers cannot drift apart:
//! [`reachable_sources`] *is* the predicate, and [`resolve`] is a lookup in it
//! rather than a second reading of the rules.
//!
//! The three are the activation validator (`check_activate_ability`), the
//! turn-menu enumerator (`enumerate::push_card_actions`) and the player-window
//! enumerator (`reaction_windows::enumerate_fast_plays`). The last is why the
//! bullets being written once matters: a zero-action ability — the `[free]`
//! icon, *"a free triggered ability that does not cost an action and may be
//! used during any player window"* — on a location, an enemy, a co-located
//! threat area, the act or the agenda reaches a player window on exactly the
//! terms an action-costed one reaches the turn menu, because both ask this
//! function.
//!
//! Three bullets are implemented. The **control** bullet — *"A card in play and
//! under his or her control. This includes his or her investigator card."* —
//! and the **co-location** bullet, verbatim:
//!
//! > A scenario card that is in play and at the same location as the
//! > investigator. This includes the location itself, encounter cards placed at
//! > that location, and all encounter cards in the threat area of any
//! > investigator at that location.
//!
//! The co-location bullet is **not** controller-scoped: *"any investigator at
//! that location"* means another investigator's threat area is reachable, which
//! Haunted 01098's ruling states directly (<https://arkhamdb.com/card/01098>):
//!
//! > Any investigator at the same location as the investigator with Haunted in
//! > their threat area may trigger the \[action\]\[action\] to discard Haunted, as
//! > per the FAQ \[V1.0, section 2.1\].
//!
//! The third bullet lands here too — *"The current act or current agenda
//! card."* It is the one bullet with **no gate at all**: not control, not
//! co-location. Disrupting the Ritual 01148's ruling says so about the printed
//! card (<https://arkhamdb.com/card/01148>), verbatim:
//!
//! > Your investigator doesn't need to be at the Ritual Site in order to
//! > activate the ability of this act card.
//!
//! An investigator therefore reaches the current act and the current agenda from
//! wherever they stand, which is why [`reachable_sources`] gates them on
//! nothing while every co-location arm is gated on standing somewhere.
//!
//! Reachability says only *which sources are addressable*. It never widens what
//! is **legal**: everything `Appendix_I_Initiation_Sequence.md` requires still
//! runs afterwards in `check_activate_ability` — *"determine if the card can be
//! played, or if the ability can be initiated, at this time. (This includes
//! verifying that the resolution of the effect has the potential to change the
//! game state.)"*, and that the cost can be paid.

use std::borrow::Cow;

use card_dsl::card_data::{CardCode, CardType};

use crate::card_registry::CardRegistry;
use crate::engine::board::{self, BoardCard, Placement, SourceCard};
use crate::state::{AbilitySource, CardInPlay, GameState, InPlayState, InvestigatorId, LocationId};

/// Every ability source `investigator` can reach, paired with the record that
/// carries the abilities.
///
/// It is the [board walk](board::walk) filtered by the three bullets, so it is
/// in the walk's order (ADR 0018) — every investigator's cards first, the
/// active investigator's leading, then each location with its cards, each enemy
/// with its attachments, the act and the agenda. The order is what the turn menu
/// and the player window list options in, so it must stay deterministic, which
/// the walk is. Options are routed per board card, so the order *across* cards
/// is presentation only; the order of one card's abilities is the card's own.
///
/// - **Control:** the investigator's own investigator card, play area and
///   threat area.
/// - **Co-location**, for an investigator standing at a location on the map:
///   the location itself, its attachments, the cards put into play at it, each
///   enemy at it with its attachments, and the **encounter** cards in the
///   threat areas of the other investigators there.
/// - **The current act and agenda**, from anywhere.
///
/// The acting investigator's own threat area is yielded once, under the control
/// bullet.
///
/// Empty for an investigator who is not in `state`. An investigator who is not
/// at a location (one in the setup phase, or one who has left the board) skips
/// the co-location bullet and **keeps** the act and the agenda: that bullet is
/// gated on nothing.
///
/// Not filtered by elimination: an investigator who has left the board is at no
/// location, so co-location already reaches nothing of theirs, and their own
/// control bullet answers an activation they cannot take anyway.
pub(crate) fn reachable_sources<'a>(
    state: &'a GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
) -> Vec<(AbilitySource, SourceCard<'a>)> {
    let Some(inv) = state.investigators.get(&investigator) else {
        return Vec::new();
    };
    // Co-location is gated on standing at a location that is on the map.
    let here = inv
        .current_location
        .filter(|id| state.locations.contains_key(id));
    board::walk(state)
        .into_iter()
        .filter(|card| reaches(state, cards, investigator, here, card))
        .map(|card| (card.source, card.card))
        .collect()
}

/// Whether `investigator`, standing at `here`, reaches the walked `card` under
/// one of the three bullets.
fn reaches(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
    here: Option<LocationId>,
    card: &BoardCard<'_>,
) -> bool {
    match card.placement {
        // The control bullet: *"A card in play and under his or her control.
        // This includes his or her investigator card."*
        //
        // It is a slightly *wider* set than "a card in play and under his or
        // her control", and deliberately so for this use: the threat area also
        // holds **encounter** cards, which the scenario owns and controls.
        // Frozen in Fear 01164 is not one of your cards — per the official FAQ,
        // *"In general, 'your cards' are the cards you currently control. If you
        // own a card but do not control it, it is not 'yours' for the purposes
        // of abilities."* (`data/official-faq/Frequently_Asked_Questions.md`.)
        // Reaching such a card's ability from this seat is still right, because
        // a threat-area encounter card's Forced abilities are the acting
        // investigator's to resolve.
        Placement::InvestigatorCard(id) | Placement::PlayArea(id) | Placement::ThreatArea(id)
            if id == investigator =>
        {
            true
        }
        // "all encounter cards in the threat area of any investigator at that
        // location" — *any*, so this is other people's threat areas too
        // (Haunted 01098's ruling), but only their **encounter** cards:
        // a player card there is its bearer's alone. "Encounter" is read off
        // the card type, so a player-owned **treachery** weakness counts, as
        // Hospital Debts 01011's ruling needs (<https://arkhamdb.com/card/01011>):
        // *"Any investigator at the same location as "Skids" O'Toole with
        // Hospital Debts in his threat area may trigger the [lighting] to add
        // resources to Hospital Debts"*.
        Placement::ThreatArea(_) => {
            here.is_some()
                && card.placement.location(state) == here
                && is_encounter_card(cards, card)
        }
        // Co-location is not control: a co-located investigator's own
        // investigator card and assets are theirs alone.
        Placement::InvestigatorCard(_) | Placement::PlayArea(_) => false,
        // *"The current act or current agenda card."* — the one bullet
        // with no gate at all, so an investigator between locations still
        // reaches both.
        Placement::Act | Placement::Agenda => true,
        // "the location itself", and "encounter cards placed at that location":
        // its attachments (Obscuring Fog 01168), the cards put into play at it
        // (Lita Chantler 01117, whom nobody controls, so this is the only way
        // she is reached at all), and the enemies standing on it with
        // their attachments — the Parley abilities are printed on enemies
        // (Herman Collins 01138, Mob Enforcer 01101).
        //
        // The bullet says *scenario* card, and attachments are taken
        // unfiltered: `Effect::AttachSelfToLocation` has one caller in the
        // corpus and it is an encounter card, so no player card can sit in
        // either collection today. The day one can — an attaching player asset
        // — this is where the encounter / player distinction goes, the way the
        // threat-area arm above already draws it.
        Placement::Location(_)
        | Placement::LocationAttachment(_)
        | Placement::AtLocation(_)
        | Placement::Enemy(_)
        | Placement::EnemyAttachment(_) => here.is_some() && card.placement.location(state) == here,
    }
}

/// Whether the card has an encounter cardtype, read through the registry.
///
/// A code the registry doesn't know is a fixture or corpus gap: it panics in
/// debug builds, and in release counts as an encounter card, matching the
/// other metadata fallbacks — excluded only when it is known to be a player
/// card.
fn is_encounter_card(cards: &CardRegistry, card: &BoardCard<'_>) -> bool {
    let meta = cards.metadata_for(card.code());
    debug_assert!(
        meta.is_some(),
        "reachability: the card registry has no metadata for threat-area card {:?}",
        card.code(),
    );
    let Some(meta) = meta else {
        return true;
    };
    !matches!(
        meta.card_type(),
        CardType::Investigator | CardType::Asset | CardType::Event | CardType::Skill
    )
}

/// The card `source` names right now, wherever it sits — **existence, not
/// reachability**. `None` once the source has left the board.
///
/// The deliberate contrast with [`reachable_sources`], which sits directly
/// above: that predicate answers *"may **this investigator** use an ability
/// from this source"*, and is gated on control and co-location. This one
/// answers only *"what is the source now"*, because its caller is the forced /
/// reaction path (`reaction_windows::candidate_source_present`, the
/// [`LapseReason::SourceGone`](crate::engine::LapseReason::SourceGone) probe)
/// and **a forced ability is not restricted to sources its controller could
/// legally use**: Silver Twilight Acolyte 01102's *"Forced - After Silver
/// Twilight Acolyte attacks: Place 1 doom on the current agenda."* resolves
/// whether or not the investigator it just attacked may "use" that enemy.
/// Routing the probe through reachability would report a still-present enemy as
/// gone the moment the defender moved.
///
/// It returns the **card** rather than a bare `bool` so that a caller holding a
/// candidate can ask the sharper question in one step — *is the source still
/// there **and** still the card this candidate was minted from* — which is what
/// [`Act`](AbilitySource::Act) and [`Agenda`](AbilitySource::Agenda) need:
/// those two name *the current* one, so an advanced act is not "gone" but is no
/// longer the card whose ability was scanned. Comparing
/// [`SourceCard::code`] against the candidate's code answers that without any
/// caller re-deriving which board card the source is.
///
/// [`InPlay`](AbilitySource::InPlay) is answered board-wide by
/// [`board::find_instance`] — any investigator's controlled collections, a
/// location's attachments or the cards put into play at it, or an enemy's
/// attachments — matching
/// the collections [`reachable_sources`] reads, so a co-located threat-area card
/// is not reported gone just because its controller is not the
/// candidate's.
pub(crate) fn source_card(state: &GameState, source: AbilitySource) -> Option<SourceCard<'_>> {
    match source {
        AbilitySource::InPlay(instance_id) => {
            board::find_instance(state, instance_id).map(|(card, _)| SourceCard::Instance(card))
        }
        AbilitySource::Location(location_id) => {
            state.locations.get(&location_id).map(SourceCard::Location)
        }
        AbilitySource::Enemy(enemy_id) => state.enemies.get(&enemy_id).map(SourceCard::Enemy),
        AbilitySource::Act => state.act_deck.get(state.act_index).map(SourceCard::Act),
        AbilitySource::Agenda => state
            .agenda_deck
            .get(state.agenda_index)
            .map(SourceCard::Agenda),
    }
}

/// What the card `source` names has only while it is in play, to write to: the
/// mutable twin of [`source_card`]'s [`SourceCard::in_play`], found the same
/// way. `None` once the source has left the board.
pub(crate) fn in_play_mut(
    state: &mut GameState,
    source: AbilitySource,
) -> Option<&mut InPlayState> {
    match source {
        AbilitySource::InPlay(instance_id) => {
            board::find_instance_mut(state, instance_id).map(|(card, _)| &mut card.in_play)
        }
        AbilitySource::Location(location_id) => state
            .locations
            .get_mut(&location_id)
            .map(|location| &mut location.in_play),
        AbilitySource::Enemy(enemy_id) => state
            .enemies
            .get_mut(&enemy_id)
            .map(|enemy| &mut enemy.in_play),
        AbilitySource::Act => state
            .act_deck
            .get_mut(state.act_index)
            .map(|act| &mut act.in_play),
        AbilitySource::Agenda => state
            .agenda_deck
            .get_mut(state.agenda_index)
            .map(|agenda| &mut agenda.in_play),
    }
}

/// Every reachable source paired with its card code, materialized so the caller
/// can consult the validator (which borrows `state` again) while iterating.
///
/// The enumerators' shared shape: the turn menu and the fast window ask the same
/// question of the same predicate and differ only in what they do with the
/// answer.
pub(crate) fn reachable_source_codes(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
) -> Vec<(AbilitySource, CardCode)> {
    reachable_sources(state, cards, investigator)
        .into_iter()
        .map(|(source, card)| (source, card.code().clone()))
        .collect()
}

/// The record behind `source`, or the rejection reason if `investigator` cannot
/// reach it.
///
/// Defined as a lookup in [`reachable_sources`] rather than as its own scan, so
/// "can this investigator reach this source" and "which sources does this
/// investigator have" are the same sentence read in two directions.
pub(crate) fn resolve<'a>(
    state: &'a GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
    source: AbilitySource,
) -> Result<SourceCard<'a>, Cow<'static, str>> {
    reachable_sources(state, cards, investigator)
        .into_iter()
        .find(|(candidate, _)| *candidate == source)
        .map(|(_, card)| card)
        .ok_or_else(|| unreachable_reason(investigator, source))
}

/// The mutable peer of [`resolve`], for cost payment: the same instance,
/// addressed by identity at the moment it is paid against. `None` for a
/// source with no card instance behind it — a location, an enemy, the act or the
/// agenda — which is why `check_activate_ability` refuses a source-referencing
/// cost on one before any payment starts.
///
/// Reachability is re-checked, not assumed: a cost earlier in the same
/// activation can remove the source from play, and the answer then is
/// legitimately "gone" rather than a stale position (see
/// `pay_activation_costs`).
///
/// **Reachability is decided by [`resolve`], never re-derived here.** This
/// function only re-finds mutably what the predicate already said is reachable,
/// which is why the second walk is over the whole board: a source reachable
/// under a bullet the acting investigator does not control it under — a
/// co-located threat area — must still be payable against. Deciding
/// reachability twice is how the validator and the cost path would come to
/// disagree.
pub(crate) fn resolve_mut<'a>(
    state: &'a mut GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
    source: AbilitySource,
) -> Option<&'a mut CardInPlay> {
    let instance = resolve(state, cards, investigator, source)
        .ok()?
        .instance()?
        .instance_id;
    board::find_instance_mut(state, instance).map(|(card, _)| card)
}

/// Rejection reason for a source `investigator` cannot reach. Reasons reach the
/// client, so it reads as a sentence.
fn unreachable_reason(investigator: InvestigatorId, source: AbilitySource) -> Cow<'static, str> {
    format!(
        "ActivateAbility: {investigator:?} cannot reach {source:?} — it is neither a card in \
         play under their control, nor a scenario card at their location, nor the current act \
         or agenda (RR \"Triggered Abilities\")",
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::enumerate::{self, TurnAction};
    use crate::state::{AbilityAddress, CardInstanceId, EnemyId, GameStateBuilder, Owner};
    use crate::test_support::{
        self, act, agenda, enemy, location, seat, BoardLookup as _, TEST_REGISTRIES, TEST_REGISTRY,
    };

    const STUDY: LocationId = LocationId(1);
    const HALLWAY: LocationId = LocationId(2);

    /// An asset; investigator 1 has one in play.
    const ASSET: &str = "01020";
    /// The card in investigator 1's own threat area.
    const MY_THREAT: &str = "01098";
    /// The card in the threat area of investigator 2, co-located in the Study.
    /// Co-location reaches it only as an encounter card, so the registry must
    /// know its cardtype.
    const NEIGHBOUR_THREAT: &str = test_support::TEST_TREACHERY;
    /// The card in the threat area of investigator 3, in the Hallway.
    const ELSEWHERE_THREAT: &str = "01100";

    // A seat cannot place location or enemy attachments, nor a card at a
    // location, so those are staged by hand under named ids; seated cards are
    // minted past them.
    const STUDY_ATTACHMENT: CardInstanceId = CardInstanceId(40);
    const HALLWAY_ATTACHMENT: CardInstanceId = CardInstanceId(41);
    const GHOUL_ATTACHMENT: CardInstanceId = CardInstanceId(50);
    const AT_STUDY: CardInstanceId = CardInstanceId(60);
    const AT_HALLWAY: CardInstanceId = CardInstanceId(61);

    fn card(code: &str, instance: CardInstanceId, owner: Owner) -> CardInPlay {
        CardInPlay::enter_play(CardCode::new(code), instance, owner)
    }

    /// The instance id of `investigator`'s investigator card.
    fn investigator_card(state: &GameState, investigator: InvestigatorId) -> CardInstanceId {
        state.investigators[&investigator]
            .investigator_card
            .instance_id
    }

    /// Two investigators in the Study and one in the Hallway, each with a
    /// threat-area card; a ghoul in the Study and another in the Hallway; an
    /// attachment on each location.
    ///
    /// Investigator 1 is the one doing the reaching.
    fn board() -> GameState {
        board_builder().build()
    }

    /// [`board`], before it is built.
    fn board_builder() -> GameStateBuilder {
        GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_location(
                location(STUDY)
                    .attachments([card("01168", STUDY_ATTACHMENT, Owner::EncounterDeck)])
                    .cards_at_location([card("01117", AT_STUDY, Owner::Scenario)]),
            )
            .with_location(
                location(HALLWAY)
                    .attachments([card("01168", HALLWAY_ATTACHMENT, Owner::EncounterDeck)])
                    .cards_at_location([card("01117", AT_HALLWAY, Owner::Scenario)]),
            )
            .with_enemy(enemy(1).at(STUDY).attachments([card(
                "02256",
                GHOUL_ATTACHMENT,
                Owner::EncounterDeck,
            )]))
            .with_enemy(enemy(2).at(HALLWAY))
            .with_seat(seat(1).at(STUDY).in_play([ASSET]).threat_area([MY_THREAT]))
            .with_seat(seat(2).at(STUDY).threat_area([NEIGHBOUR_THREAT]))
            .with_seat(seat(3).at(HALLWAY).threat_area([ELSEWHERE_THREAT]))
    }

    fn sources_for(state: &GameState, investigator: InvestigatorId) -> Vec<AbilitySource> {
        reachable_sources(state, &TEST_REGISTRY, investigator)
            .into_iter()
            .map(|(source, _)| source)
            .collect()
    }

    #[test]
    fn control_bullet_reaches_investigator_card_cards_in_play_and_own_threat_area() {
        let state = board();
        let sources = sources_for(&state, InvestigatorId(1));
        assert_eq!(
            &sources[..3],
            &[
                AbilitySource::InPlay(investigator_card(&state, InvestigatorId(1))),
                AbilitySource::InPlay(state.in_play(InvestigatorId(1), ASSET)),
                AbilitySource::InPlay(state.in_play(InvestigatorId(1), MY_THREAT)),
            ],
            "the control bullet comes first, and covers the investigator card, cards in play \
             and the investigator's own threat area, in that order",
        );
    }

    /// *"This includes the location itself, encounter cards placed at that
    /// location, and all encounter cards in the threat area of any investigator
    /// at that location."*
    #[test]
    fn colocation_bullet_reaches_the_location_its_encounter_cards_and_colocated_threat_areas() {
        let state = board();
        let sources = sources_for(&state, InvestigatorId(1));
        for (expected, why) in [
            (AbilitySource::Location(STUDY), "the location itself"),
            (
                AbilitySource::InPlay(STUDY_ATTACHMENT),
                "an encounter card attached to the location",
            ),
            (
                AbilitySource::Enemy(EnemyId(1)),
                "an enemy placed at the location",
            ),
            (
                AbilitySource::InPlay(GHOUL_ATTACHMENT),
                "an encounter card attached to that enemy",
            ),
            (
                AbilitySource::InPlay(state.in_play(InvestigatorId(2), NEIGHBOUR_THREAT)),
                "a co-located investigator's threat area (Haunted 01098's ruling)",
            ),
        ] {
            assert!(
                sources.contains(&expected),
                "{why} should be reachable; sources were {sources:?}",
            );
        }
    }

    /// A co-located threat-area card is reached only as an encounter card, so
    /// a code the registry doesn't know is a fixture or corpus gap rather than
    /// an encounter card: a debug build says so.
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "reachability: the card registry has no metadata for \
                               threat-area card CardCode(\"NOT_A_CARD\")")]
    fn an_unknown_colocated_threat_area_card_panics_in_debug() {
        let state = GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_location(location(STUDY))
            .with_seat(seat(1).at(STUDY))
            .with_seat(seat(2).at(STUDY).threat_area(["NOT_A_CARD"]))
            .build();
        let _ = sources_for(&state, InvestigatorId(1));
    }

    #[test]
    fn nothing_at_another_location_is_reachable() {
        let state = board();
        let sources = sources_for(&state, InvestigatorId(1));
        for (unexpected, why) in [
            (AbilitySource::Location(HALLWAY), "another location"),
            (
                AbilitySource::InPlay(HALLWAY_ATTACHMENT),
                "an encounter card attached to another location",
            ),
            (AbilitySource::Enemy(EnemyId(2)), "an enemy elsewhere"),
            (
                AbilitySource::InPlay(state.in_play(InvestigatorId(3), ELSEWHERE_THREAT)),
                "the threat area of an investigator at another location",
            ),
            (
                AbilitySource::InPlay(AT_HALLWAY),
                "a card put into play at another location",
            ),
        ] {
            assert!(
                !sources.contains(&unexpected),
                "{why} must stay out of reach; sources were {sources:?}",
            );
        }
    }

    /// A card put into play **at** the location is reached by the same
    /// co-location bullet as the location's attachments, and by nothing else:
    /// nobody controls it, so the control bullet never yields it.
    #[test]
    fn a_card_put_into_play_at_the_location_is_reachable() {
        let state = board();
        let sources = sources_for(&state, InvestigatorId(1));
        assert!(
            sources.contains(&AbilitySource::InPlay(AT_STUDY)),
            "a card at the acting investigator's location should be reachable; sources were \
             {sources:?}",
        );
        for inv in state.investigators.values() {
            assert!(
                !inv.controlled_card_instances()
                    .any(|c| c.instance_id == AT_STUDY),
                "an uncontrolled card at a location is in nobody's controlled collections",
            );
        }
    }

    /// The presence probe (`source_card`) is board-wide, so a forced or
    /// reaction candidate minted from an uncontrolled card at a location is
    /// not reported gone.
    #[test]
    fn source_card_finds_a_card_put_into_play_at_a_location() {
        let state = board();
        let found = source_card(&state, AbilitySource::InPlay(AT_STUDY))
            .expect("a card at a location is on the board");
        assert_eq!(found.code().as_str(), "01117");
    }

    /// Co-location is not control: a co-located investigator's *assets* are
    /// theirs alone. Only the threat area is shared by the bullet, because only
    /// the threat area holds scenario cards.
    #[test]
    fn a_colocated_investigators_own_cards_in_play_are_still_not_reachable() {
        let mut state = board();
        let theirs = state.card_instance_ids.mint();
        state
            .investigators
            .get_mut(&InvestigatorId(2))
            .expect("neighbour is on the board")
            .cards_in_play
            .push(card(ASSET, theirs, Owner::Investigator(InvestigatorId(2))));
        let sources = sources_for(&state, InvestigatorId(1));
        assert!(
            !sources.contains(&AbilitySource::InPlay(theirs)),
            "sources were {sources:?}",
        );
    }

    /// Investigator 1 and investigator 2 in the Study, investigator 1 with a
    /// player card ([`test_support::TEST_ASSET`]) and an encounter card
    /// ([`test_support::TEST_TREACHERY`]) in their threat area, each
    /// carrying one `[action]` ability. `turn` is the investigator whose turn
    /// is open.
    fn threat_area_with_a_player_card_and_a_treachery(turn: InvestigatorId) -> GameState {
        GameStateBuilder::new()
            .with_registries(TEST_REGISTRIES)
            .with_location(location(STUDY))
            .with_seat(
                seat(1)
                    .at(STUDY)
                    .threat_area([test_support::TEST_ASSET, test_support::TEST_TREACHERY]),
            )
            .with_seat(seat(2).at(STUDY))
            .open_turn(turn)
            .build()
    }

    /// The threat-area player card and treachery of
    /// [`threat_area_with_a_player_card_and_a_treachery`], as sources.
    fn player_card_and_treachery(state: &GameState) -> (AbilitySource, AbilitySource) {
        (
            AbilitySource::InPlay(state.in_play(InvestigatorId(1), test_support::TEST_ASSET)),
            AbilitySource::InPlay(state.in_play(InvestigatorId(1), test_support::TEST_TREACHERY)),
        )
    }

    /// *"all **encounter** cards in the threat area of any investigator at
    /// that location"*: co-location reaches another investigator's
    /// threat-area treachery, not a player card sitting beside it. The bearer
    /// reaches both, through control.
    #[test]
    fn colocation_reaches_only_encounter_cards_in_another_investigators_threat_area() {
        let state = threat_area_with_a_player_card_and_a_treachery(InvestigatorId(1));
        let (player_card, treachery) = player_card_and_treachery(&state);
        let a_reaches = sources_for(&state, InvestigatorId(1));
        assert!(
            a_reaches.contains(&player_card) && a_reaches.contains(&treachery),
            "the bearer reaches both through control; sources were {a_reaches:?}",
        );
        let b_reaches = sources_for(&state, InvestigatorId(2));
        assert!(
            b_reaches.contains(&treachery),
            "a co-located investigator reaches the encounter card; sources were {b_reaches:?}",
        );
        assert!(
            !b_reaches.contains(&player_card),
            "a co-located investigator must not reach a player card in another's threat area; \
             sources were {b_reaches:?}",
        );
    }

    /// The same boundary, as the turn menu shows it: on investigator 2's
    /// turn the treachery's `[action]` ability is offered and the player
    /// card's is not; on the bearer's turn both are.
    #[test]
    fn a_colocated_investigators_turn_offers_only_the_encounter_cards_action() {
        let activation = |investigator, source| TurnAction::ActivateAbility {
            investigator,
            source,
            address: AbilityAddress::Printed(0),
        };
        let (a, b) = (InvestigatorId(1), InvestigatorId(2));

        let state = threat_area_with_a_player_card_and_a_treachery(b);
        let (player_card, treachery) = player_card_and_treachery(&state);
        let menu = enumerate::legal_actions(&state, &TEST_REGISTRY);
        assert!(
            menu.contains(&activation(b, treachery)),
            "the co-located investigator is offered the treachery's action; menu was {menu:?}",
        );
        assert!(
            !menu.contains(&activation(b, player_card)),
            "the co-located investigator must not be offered the player card's action; \
             menu was {menu:?}",
        );

        let state = threat_area_with_a_player_card_and_a_treachery(a);
        let (player_card, treachery) = player_card_and_treachery(&state);
        let menu = enumerate::legal_actions(&state, &TEST_REGISTRY);
        assert!(
            menu.contains(&activation(a, player_card)) && menu.contains(&activation(a, treachery)),
            "the bearer is offered both actions; menu was {menu:?}",
        );
    }

    #[test]
    fn own_threat_area_is_offered_exactly_once() {
        let state = board();
        let sources = sources_for(&state, InvestigatorId(1));
        assert_eq!(
            sources
                .iter()
                .filter(
                    |s| **s == AbilitySource::InPlay(state.in_play(InvestigatorId(1), MY_THREAT))
                )
                .count(),
            1,
            "the control bullet already yielded it; the co-location pass must skip the acting \
             investigator; sources were {sources:?}",
        );
    }

    #[test]
    fn another_investigators_card_is_not_reachable() {
        let state = board();
        let err = resolve(
            &state,
            &TEST_REGISTRY,
            InvestigatorId(1),
            AbilitySource::InPlay(state.in_play(InvestigatorId(3), ELSEWHERE_THREAT)),
        )
        .expect_err("a threat-area card at another location is out of reach");
        assert!(
            err.contains("cannot reach"),
            "the reason should say the source is unreachable, got: {err}",
        );
    }

    #[test]
    fn resolve_returns_the_record_behind_a_reachable_source() {
        let state = board();
        let ward = resolve(
            &state,
            &TEST_REGISTRY,
            InvestigatorId(1),
            AbilitySource::InPlay(state.in_play(InvestigatorId(1), MY_THREAT)),
        )
        .expect("own threat-area card is reachable");
        assert_eq!(ward.code().as_str(), MY_THREAT);
        assert_eq!(
            ward.instance().map(|c| c.instance_id),
            Some(state.in_play(InvestigatorId(1), MY_THREAT)),
        );

        let study = resolve(
            &state,
            &TEST_REGISTRY,
            InvestigatorId(1),
            AbilitySource::Location(STUDY),
        )
        .expect("the location an investigator stands at is reachable");
        assert_eq!(study.code(), &state.locations[&STUDY].code);
        assert!(
            study.instance().is_none() && !study.exhausted() && study.uses().is_empty(),
            "a location carries no per-instance state",
        );

        let ghoul = resolve(
            &state,
            &TEST_REGISTRY,
            InvestigatorId(1),
            AbilitySource::Enemy(EnemyId(1)),
        )
        .expect("a co-located enemy is reachable");
        assert_eq!(ghoul.code(), &state.enemies[&EnemyId(1)].code);
        assert!(ghoul.instance().is_none());
    }

    #[test]
    fn an_investigator_absent_from_state_reaches_nothing() {
        let state = board();
        assert!(reachable_sources(&state, &TEST_REGISTRY, InvestigatorId(9)).is_empty());
    }

    /// An investigator who is not on the board (setup, or eliminated) still
    /// reaches their own cards — the control bullet does not depend on standing
    /// anywhere — and, on this board, nothing else: `board()` loads no act or
    /// agenda deck, so the third bullet has nothing to offer either. The act and
    /// agenda half of that is
    /// [`an_investigator_at_no_location_still_reaches_the_act_and_agenda`].
    #[test]
    fn an_investigator_at_no_location_reaches_only_the_control_bullet() {
        let mut state = board();
        state
            .investigators
            .get_mut(&InvestigatorId(1))
            .expect("on the board")
            .current_location = None;
        assert_eq!(
            sources_for(&state, InvestigatorId(1)),
            vec![
                AbilitySource::InPlay(investigator_card(&state, InvestigatorId(1))),
                AbilitySource::InPlay(state.in_play(InvestigatorId(1), ASSET)),
                AbilitySource::InPlay(state.in_play(InvestigatorId(1), MY_THREAT)),
            ],
        );
    }

    /// The write side has to reach every collection the read side does,
    /// including ones the acting investigator does not own.
    #[test]
    fn resolve_mut_addresses_instances_anywhere_the_predicate_reached() {
        let mut state = board();
        for instance in [
            state.in_play(InvestigatorId(1), MY_THREAT), // own threat area
            state.in_play(InvestigatorId(2), NEIGHBOUR_THREAT), // a co-located investigator's threat area
            STUDY_ATTACHMENT,                                   // a location attachment
            GHOUL_ATTACHMENT,                                   // an enemy attachment
        ] {
            let card = resolve_mut(
                &mut state,
                &TEST_REGISTRY,
                InvestigatorId(1),
                AbilitySource::InPlay(instance),
            )
            .unwrap_or_else(|| panic!("{instance:?} is reachable, so it must be addressable"));
            card.exhausted = true;
        }
        assert!(state.investigators[&InvestigatorId(2)].threat_area[0].exhausted);
        assert!(state.locations[&STUDY].attachments[0].exhausted);
        assert!(state.enemies[&EnemyId(1)].attachments[0].exhausted);
    }

    /// A source with no card instance has nothing to mutate, which is why a
    /// source-referencing cost on one is refused before payment starts.
    #[test]
    fn resolve_mut_is_none_for_an_unreachable_source_and_for_one_without_an_instance() {
        let mut state = board();
        let elsewhere = state.in_play(InvestigatorId(3), ELSEWHERE_THREAT);
        assert!(resolve_mut(
            &mut state,
            &TEST_REGISTRY,
            InvestigatorId(1),
            AbilitySource::InPlay(elsewhere),
        )
        .is_none());
        assert!(resolve_mut(
            &mut state,
            &TEST_REGISTRY,
            InvestigatorId(1),
            AbilitySource::Location(STUDY)
        )
        .is_none());
        assert!(resolve_mut(
            &mut state,
            &TEST_REGISTRY,
            InvestigatorId(1),
            AbilitySource::Enemy(EnemyId(1))
        )
        .is_none());
    }
    // --- The act / agenda bullet -------------------------------------------
    //
    // *"The current act or current agenda card."* — the one bullet gated on
    // nothing at all.

    /// Act 1 of the staged deck.
    const ACT_ONE: &str = "_act_one";
    /// Act 2 — the act that supersedes [`ACT_ONE`].
    const ACT_TWO: &str = "_act_two";
    /// The one agenda.
    const AGENDA: &str = "_agenda";

    /// [`board`] with a two-act deck and a one-agenda deck loaded, cursors at
    /// the front.
    fn board_with_scenario_decks() -> GameState {
        scenario_decks(board_builder()).build()
    }

    fn scenario_decks(board: GameStateBuilder) -> GameStateBuilder {
        board
            .with_act_deck([act(ACT_ONE, 2), act(ACT_TWO, 3)])
            .with_agenda_deck([agenda(AGENDA, 3)])
    }

    /// Not location-gated: the investigator in the Study and the one in the
    /// Hallway reach the same two board cards.
    #[test]
    fn the_act_and_agenda_are_reachable_from_every_location() {
        let state = board_with_scenario_decks();
        for investigator in [InvestigatorId(1), InvestigatorId(3)] {
            let sources = sources_for(&state, investigator);
            assert!(
                sources.contains(&AbilitySource::Act) && sources.contains(&AbilitySource::Agenda),
                "{investigator:?} should reach both board cards wherever they stand; \
                 sources were {sources:?}",
            );
        }
    }

    /// The co-location bullet bails out for an investigator who is nowhere on
    /// the map; the act/agenda bullet must not bail out with it.
    #[test]
    fn an_investigator_at_no_location_still_reaches_the_act_and_agenda() {
        let mut state = board_with_scenario_decks();
        state
            .investigators
            .get_mut(&InvestigatorId(1))
            .expect("on the board")
            .current_location = None;
        let sources = sources_for(&state, InvestigatorId(1));
        assert!(
            sources.contains(&AbilitySource::Act) && sources.contains(&AbilitySource::Agenda),
            "the third bullet is gated on nothing; sources were {sources:?}",
        );
        assert!(
            !sources.contains(&AbilitySource::Location(STUDY)),
            "the co-location bullet still bails out; sources were {sources:?}",
        );
    }

    /// The descriptor names *the current* act, not an act by position, so
    /// advancing the cursor silently re-points it — the superseded act's
    /// abilities are simply not addressable any more.
    #[test]
    fn the_source_follows_the_cursor_to_the_current_act() {
        let mut state = board_with_scenario_decks();
        assert_eq!(
            resolve(
                &state,
                &TEST_REGISTRY,
                InvestigatorId(1),
                AbilitySource::Act
            )
            .expect("act one is current")
            .code()
            .as_str(),
            ACT_ONE,
        );

        state.act_index = 1;
        assert_eq!(
            resolve(
                &state,
                &TEST_REGISTRY,
                InvestigatorId(1),
                AbilitySource::Act
            )
            .expect("act two is now current")
            .code()
            .as_str(),
            ACT_TWO,
            "the superseded act is no longer what the source names",
        );
    }

    /// A fixture with no acts, or a scenario whose cursor has run off the end
    /// of its deck, has no board source to offer.
    #[test]
    fn an_absent_act_or_agenda_is_not_reachable() {
        for (state, why) in [
            (board(), "no act or agenda deck is loaded"),
            (
                scenario_decks(board_builder())
                    .with_current_act(2)
                    .with_current_agenda(1)
                    .build(),
                "both cursors have run off the end of their decks",
            ),
        ] {
            let sources = sources_for(&state, InvestigatorId(1));
            assert!(
                !sources.contains(&AbilitySource::Act) && !sources.contains(&AbilitySource::Agenda),
                "{why}, so neither board card is reachable; sources were {sources:?}",
            );
            assert!(
                resolve(
                    &state,
                    &TEST_REGISTRY,
                    InvestigatorId(1),
                    AbilitySource::Act
                )
                .is_err(),
                "{why}, so resolving the act must fail",
            );
            assert!(
                resolve(
                    &state,
                    &TEST_REGISTRY,
                    InvestigatorId(1),
                    AbilitySource::Agenda
                )
                .is_err(),
                "{why}, so resolving the agenda must fail",
            );
        }
    }

    /// Neither board card carries per-instance state, so neither can be the
    /// target of an exhaust, uses or discard-self cost.
    #[test]
    fn neither_board_card_carries_per_instance_state() {
        let mut state = board_with_scenario_decks();
        for source in [AbilitySource::Act, AbilitySource::Agenda] {
            let card =
                resolve(&state, &TEST_REGISTRY, InvestigatorId(1), source).expect("reachable");
            assert!(
                card.instance().is_none() && !card.exhausted() && card.uses().is_empty(),
                "{source:?} should carry no per-instance state",
            );
            assert!(resolve_mut(&mut state, &TEST_REGISTRY, InvestigatorId(1), source).is_none());
        }
    }
}
