//! The scenario row atop the board (above the map): the victory display and
//! the encounter discard pile, drawn as [`Pile`]s, then the encounter deck,
//! the agenda and the act.
//!
//! A pure render of `GameState` (mirrors `map::location_map`): the current act
//! and agenda render as their card images, of the side the row shows
//! (`deck_face`), with the agenda's doom as a corner badge whose popover adds
//! the doom in play altogether, which its threshold is compared with. A hover
//! [`Popover`] shows the image at native size. Each falls back to the
//! header-only card (the name from the corpus by `code`), whose hover shows
//! the face's printed text.
//!
//! The images print the agenda's doom threshold and the act's clue
//! requirement, so only the fallbacks state them: the agenda's reads
//! `doom N/T`, and `doom N/T, P in play` when other cards hold doom. The act
//! has no running clue counter (clues sit on locations/investigators), so the
//! fallback reads `clues to advance: N` rather than a fake `0/N`
//! ([`clue_line`]). Both cards glow + open a context menu when the live prompt anchors an option to them
//! (`OptionTarget::Act`/`Agenda`); inert otherwise.

use card_dsl::card_data::{CardCode, CardMetadata, ClueValue};
use game_core::card_registry::CardRegistry;
use game_core::engine::{board, OptionTarget};
use game_core::state::{Act, AdvanceDeck, AdvanceStep, Agenda, GameState};
use leptos::prelude::*;

use crate::badge::{self, Badge, SlotHovers};
use crate::card::{self, Face};
use crate::card_image::{CardImage, Frame};
use crate::interaction;
use crate::pile::Pile;
use crate::popover::{Hover, Popover};
use crate::{controls, registry};

/// Which face an advancing act/agenda should show: `Reverse` once the advance has
/// passed its acknowledge (`step` ≥ `FireReverse`), else `Front`. `Front` when the
/// deck isn't advancing.
pub(crate) fn deck_face(game: &GameState, deck: AdvanceDeck) -> Face {
    match game.advance_step(deck) {
        None | Some(AdvanceStep::Announce | AdvanceStep::AwaitAck) => Face::Front,
        Some(AdvanceStep::FireReverse | AdvanceStep::Finalize) => Face::Reverse,
    }
}

/// The card image of the side of an act or agenda the row shows on `face`:
/// its back side (`<code>b.png`) exactly while [`deck_face`] shows its
/// reverse, its front otherwise.
fn side_image(code: &CardCode, face: Face) -> CardImage {
    match face {
        Face::Front => CardImage::front(code),
        Face::Reverse => CardImage::back_or_front(code),
    }
}

/// The act's front-face clue line, `None` for an act that advances on a
/// non-clue objective.
///
/// A per-investigator value reads `clues to advance: 2 per investigator (4)`,
/// the effective total for `game`'s investigators in parentheses; a fixed one
/// reads `clues to advance: 2`.
#[must_use]
pub fn clue_line(act: &Act, game: &GameState) -> Option<String> {
    let total = act.clues_to_advance(game)?;
    Some(match act.printed_clues? {
        ClueValue::PerInvestigator(n) => {
            format!("clues to advance: {n} per investigator ({total})")
        }
        ClueValue::Fixed(n) => format!("clues to advance: {n}"),
    })
}

/// The current act as its card image (`side_image`), falling back to the
/// header card with its clue requirement beneath the name. Glows and opens an
/// "Advance act" context menu when the live prompt anchors an option to the
/// act (`OptionTarget::Act`) — both the
/// open-turn Advance action and the round-end advance reaction. The
/// agenda has the parallel [`AgendaCard`]. Its front-face `clue_text` arrives
/// as a prop, [`clue_line`] computed by the caller, since the total reads the
/// investigator count from `GameState`, not the `Act`.
#[expect(
    clippy::needless_pass_by_value,
    reason = "Leptos `#[component]` takes `act` by value into its owned props struct"
)]
#[component]
pub fn ActCard(act: Act, clue_text: Option<String>, face: Face) -> impl IntoView {
    let (name, text) = card::name_and_text(&act.code, face);
    let pending = interaction::pending_options_untracked();
    let menu_opts = interaction::options_for(&pending, &OptionTarget::Act);
    let actionable = !menu_opts.is_empty();
    let open = RwSignal::new(None::<(i32, i32)>);
    let mut root_class = String::from("card card--act");
    if face == Face::Reverse {
        root_class.push_str(" card--reverse");
    }
    if actionable {
        root_class.push_str(" actionable");
    }
    let hover = Hover::new();
    let popover_name = name.clone();
    let image = side_image(&act.code, face);
    // The header card, with the clue requirement beneath its name: the image
    // prints the requirement, so only the fallback carries it.
    let fallback = view! {
        <div class="card-head">
            <span class="card-kind">"Act"</span>
            <span class="card-name">{name}</span>
        </div>
        {
            // Thresholds belong to the front face only — the reverse ("1b")
            // side prints the on-advance effect, not the advance cost.
            clue_text.filter(|_| face == Face::Front).map(|line| {
                view! {
                    <div class="threshold-stats">
                        <span>{line}</span>
                    </div>
                }
            })
        }
    };
    view! {
        <article
            class={root_class}
            {..hover.handlers()}
        >
            {image.view(Frame::Slot, fallback)}
            <Popover hover=hover>
                {image.view(Frame::Hover, card::card_popover(&popover_name, text.as_deref()))}
            </Popover>
            {actionable.then(|| interaction::menu_layer(menu_opts, open))}
        </article>
    }
}

/// The current agenda as its card image, its doom a corner badge, falling
/// back to the header card with its doom track (`doom 1/3`) beneath the name.
///
/// The badge opens a popover of its own saying how much doom is in play
/// altogether. The menu's hit-layer covers the badge while the lead is asked to
/// advance, so the agenda's own popover says it as well, beneath the large
/// image, whenever other cards hold doom.
///
/// Glows and opens a "Resolve" context menu when the live prompt anchors an
/// option to the agenda (`OptionTarget::Agenda`) — an agenda-sourced forced
/// effect (What's Going On?! 01105's on-advance reverse). The mirror of
/// [`ActCard`]; `doom` is the doom on the agenda ([`GameState::agenda_doom`]) and `doom_in_play` all of it
/// ([`board::doom_in_play`]).
#[expect(
    clippy::needless_pass_by_value,
    reason = "Leptos `#[component]` takes `agenda` by value into its owned props struct"
)]
#[component]
pub fn AgendaCard(agenda: Agenda, doom: u8, doom_in_play: u32, face: Face) -> impl IntoView {
    let (name, text) = card::name_and_text(&agenda.code, face);
    let threshold = agenda.doom_threshold;
    let pending = interaction::pending_options_untracked();
    let menu_opts = interaction::options_for(&pending, &OptionTarget::Agenda);
    let actionable = !menu_opts.is_empty();
    let open = RwSignal::new(None::<(i32, i32)>);
    let mut root_class = String::from("card card--agenda");
    if face == Face::Reverse {
        root_class.push_str(" card--reverse");
    }
    if actionable {
        root_class.push_str(" actionable");
    }
    let hover = Hover::new();
    let popover_name = name.clone();
    let image = side_image(&agenda.code, face);
    // Doom sits on the front face's doom track; the reverse prints none.
    let badge = Badge::agenda_doom(doom, doom_in_play).filter(|_| face == Face::Front);
    let elsewhere = doom_in_play != u32::from(doom);
    let note = badge
        .as_ref()
        .filter(|_| elsewhere)
        .map(|badge| badge.text().to_string());
    let hovers = SlotHovers::of_agenda(hover);
    let badges = {
        let badge = badge.clone();
        move || badge.clone().into_iter().collect()
    };
    // The header card, with the doom track beneath its name: the image prints
    // the threshold and the badge the doom, so only the fallback carries it.
    let fallback = view! {
        <div class="card-head">
            <span class="card-kind">"Agenda"</span>
            <span class="card-name">{name}</span>
        </div>
        {
            // Doom belongs to the front face only — the reverse ("1b") side
            // prints the on-advance effect, not the doom track.
            (face == Face::Front).then(|| {
                let total = elsewhere.then(|| format!(", {doom_in_play} in play"));
                view! {
                    <div class="threshold-stats">
                        <span>{format!("doom {doom}/{threshold}")} {total}</span>
                    </div>
                }
            })
        }
    };
    view! {
        <article
            class={root_class}
            {..hover.handlers()}
        >
            {image.view_with_badges(Frame::Slot, badge.clone(), Some(hovers), fallback)}
            <Popover hover=hover>
                {
                    image.view_with_badges(
                        Frame::Hover,
                        badge.clone(),
                        None,
                        card::card_popover(&popover_name, text.as_deref()),
                    )
                }
                {note.clone().map(|note| view! { <div class="popover-note">{note}</div> })}
            </Popover>
            {badge::badge_popovers(badges, hovers)}
            {actionable.then(|| interaction::menu_layer(menu_opts, open))}
        </article>
    }
}

/// The scenario row atop the board.
///
/// Left to right: the victory display (with its total), the encounter discard
/// pile, the encounter deck, and the current agenda and act as cards. The act
/// and agenda are each omitted when their deck is empty (fixtures may carry
/// neither); the piles always keep their place.
pub fn scenario_row_view(game: &GameState) -> impl IntoView {
    let act_face = deck_face(game, AdvanceDeck::Act);
    let act = game.act_deck.get(game.act_index).cloned().map(|act| {
        let clue_text = clue_line(&act, game);
        view! { <ActCard act=act clue_text=clue_text face=act_face/> }
    });
    let doom = game.agenda_doom();
    let doom_in_play = board::doom_in_play(game);
    let agenda_face = deck_face(game, AdvanceDeck::Agenda);
    let agenda = game.agenda_deck.get(game.agenda_index).cloned().map(|ag| {
        view! { <AgendaCard agenda=ag doom=doom doom_in_play=doom_in_play face=agenda_face/> }
    });
    // The encounter deck sits beside the act and agenda: it is scenario-level,
    // not per-investigator, and the Mythos draw is an act on the board rather
    // than a "Confirm" with no referent.
    let encounter = controls::encounter_deck_view(game);
    // The scenario's out-of-play areas sit together on the left, its progress
    // on the right.
    let victory_points = victory_total(registry::use_cards(), &game.victory_display);
    view! {
        <section class="scenario-row">
            <Pile
                cards=game.victory_display.clone()
                label="Victory display"
                empty_text="—"
                victory_points=victory_points
            />
            <Pile cards=game.encounter_discard.clone() label="Encounter discard" empty_text="empty"/>
            {encounter}
            {agenda}
            {act}
        </section>
    }
}

/// The victory points of the cards in a victory display: the sum of each
/// card's printed Victory X. A card that prints none, and a card with no
/// metadata, counts 0.
#[must_use]
fn victory_total(cards: &CardRegistry, codes: &[CardCode]) -> u32 {
    codes
        .iter()
        .filter_map(|code| cards.metadata_for(code))
        .filter_map(CardMetadata::victory)
        .map(u32::from)
        .sum()
}

#[cfg(test)]
mod tests {
    use cards::TEST_REGISTRY;

    use super::*;

    #[test]
    fn the_ghoul_priest_is_worth_two_victory_points() {
        // Ghoul Priest 01116 prints Victory 2.
        assert_eq!(victory_total(&TEST_REGISTRY, &[CardCode::new("01116")]), 2);
    }

    #[test]
    fn a_card_with_no_metadata_is_worth_nothing() {
        assert_eq!(victory_total(&TEST_REGISTRY, &[CardCode::new("_none")]), 0);
    }
}
