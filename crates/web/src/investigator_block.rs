//! The dock's investigator block: their card image and their stat ledger.
//!
//! The card image is landscape, with the stat ledger beside it. The block's
//! deck, discard and End turn are the panel's own (`board.rs`).

use card_dsl::card_data::Skills;
use game_core::engine::OptionTarget;
use game_core::state::investigator::Investigator;
use game_core::state::CardInPlay;
use leptos::prelude::*;

use crate::card::{self, Card};
use crate::card_image::{CardImage, Frame};
use crate::controls::AnchoredControl;
use crate::interaction;
use crate::popover::{Hover, Popover};
use crate::registry;

/// The investigator card as their card image, the front, with the image at
/// native size in its hover popover. The slot's image falls back to today's
/// tile, `skills`' values on it, and the hover's to the whole [`Card`].
///
/// Like [`InPlayCardView`](crate::card::InPlayCardView), it reads
/// `PendingOptions` and, via the card's `CardInstance` anchor, glows and
/// offers an Activate / Trigger menu: a reaction on the investigator card
/// (Roland Banks 01001's) anchors there.
#[component]
pub fn InvestigatorCardView(instance: CardInPlay, skills: Skills) -> impl IntoView {
    let code = instance.code.clone();
    let pending = interaction::pending_options_untracked();
    let menu_opts =
        interaction::options_for(&pending, &OptionTarget::CardInstance(instance.instance_id));
    let actionable = !menu_opts.is_empty();
    let open = RwSignal::new(None::<(i32, i32)>);
    let hover = Hover::beside_menu(open);
    let image = CardImage::front(&code);
    let tile = card::card_tile(&code, Some(&instance), Some(skills));
    view! {
        <div class="card-slot" class:actionable={actionable} {..hover.handlers()}>
            {image.view(Frame::Slot, tile)}
            <Popover hover=hover>
                {image.view(Frame::Hover, view! { <Card code=code.clone() in_play=instance.clone()/> })}
            </Popover>
            {
                // wasm-only Activate/Trigger trigger + menu (web_sys / OutboundTx).
                #[cfg(target_arch = "wasm32")]
                actionable.then(|| interaction::menu_layer(menu_opts, open))
            }
        </div>
    }
}

/// The stat ledger beside the investigator card: what the printed card can't
/// show, one named row each.
///
/// The rows are health and sanity, resources with the Gain resource control,
/// clues, the `actions` they have left as pips, and their status, then their
/// printed skill values.
///
/// Health and sanity read as what remains of the printed maximum (`health 7/9`
/// with 2 damage), as the dock read before the ledger (#1431, decision G3).
pub fn stat_ledger(inv: &Investigator, actions: u8) -> impl IntoView {
    let cards = registry::use_cards();
    let (max_health, max_sanity) = (inv.max_health(cards), inv.max_sanity(cards));
    let health = format!("{}/{max_health}", max_health.saturating_sub(inv.damage()));
    let sanity = format!("{}/{max_sanity}", max_sanity.saturating_sub(inv.horror()));
    // Standard plus additional: "Skids" O'Toole's bought action is a pip too.
    let pips: Vec<_> = (0..actions)
        .map(|_| view! { <span class="pip">"●"</span> })
        .collect();
    let skills: Vec<_> = card::SKILLS
        .into_iter()
        .map(|skill| {
            view! {
                <div class="inv-skill">
                    <dt>{card::skill_icon(skill)}</dt>
                    <dd>{inv.skills.value(skill)}</dd>
                </div>
            }
        })
        .collect();
    view! {
        <dl class="inv-ledger">
            <div class="inv-stat inv-hp"><dt>"Health"</dt><dd>{health}</dd></div>
            <div class="inv-stat inv-san"><dt>"Sanity"</dt><dd>{sanity}</dd></div>
            <div class="inv-stat inv-resources">
                <dt>"Resources"</dt>
                <dd>
                    {inv.resources}
                    // The Gain-resource affordance sits with the number it
                    // changes.
                    <AnchoredControl
                        label="Gain resource".to_string()
                        class="resource-control"
                        target=OptionTarget::ResourcePool(inv.id)
                    />
                </dd>
            </div>
            <div class="inv-stat inv-clues"><dt>"Clues"</dt><dd>{inv.clues}</dd></div>
            <div class="inv-stat inv-actions"><dt>"Actions"</dt><dd>{pips}</dd></div>
            <div class="inv-stat inv-status">
                <dt>"Status"</dt>
                <dd>{format!("{:?}", inv.status)}</dd>
            </div>
            {skills}
        </dl>
    }
}
