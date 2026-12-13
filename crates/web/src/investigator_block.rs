//! The dock's investigator block: their card image, their skill band and
//! their stat ledger.
//!
//! The card image is landscape, the skill band beneath it, and the stat
//! ledger beside them. The block's deck, discard and End turn are the panel's
//! own (`board.rs`).

use game_core::engine::modified_value::ModifierBreakdown;
use game_core::engine::{ActionsAvailable, OptionTarget};
use game_core::state::investigator::Investigator;
use game_core::state::CardInPlay;
use leptos::prelude::*;

use crate::card;
use crate::card_image::Frame;
use crate::controls::AnchoredControl;
use crate::glyph;
use crate::modified_stats::{self, ModifiedStats};
use crate::popover::Hover;
use crate::{interaction, names, registry};

/// The investigator card as their card image, the front, with the image at
/// native size in its hover popover. The slot's image falls back to the
/// tile, and the hover's to the whole [`Card`](crate::card::Card). The skills
/// are the [`skill_band`]'s beneath it, image or not.
///
/// Like [`InPlayCardView`](crate::card::InPlayCardView), it reads
/// `PendingOptions` and, via the card's `CardInstance` anchor, glows and
/// offers an Activate / Trigger menu: a reaction on the investigator card
/// (Roland Banks 01001's) anchors there.
#[component]
pub fn InvestigatorCardView(instance: CardInPlay) -> impl IntoView {
    let code = instance.code.clone();
    let pending = interaction::pending_options_untracked();
    let menu_opts =
        interaction::options_for(&pending, &OptionTarget::CardInstance(instance.instance_id));
    let actionable = !menu_opts.is_empty();
    let open = RwSignal::new(None::<(i32, i32)>);
    let hover = Hover::beside_menu(open);
    let tile = card::card_tile(&code, Some(&instance));
    view! {
        <div class="card-slot" class:actionable={actionable} {..hover.handlers()}>
            {card::image_with_popover(code, Frame::Slot, [], tile, Some(instance), hover)}
            {
                // wasm-only Activate/Trigger trigger + menu (web_sys / OutboundTx).
                #[cfg(target_arch = "wasm32")]
                actionable.then(|| interaction::menu_layer(menu_opts, open))
            }
        </div>
    }
}

/// The skill band beneath the investigator card, one section per skill.
///
/// Four equal sections, willpower, intellect, combat and agility, each on its
/// skill's colour with its glyph and value, named for both (`willpower 3`).
/// The values are the modified ones (`stats`). One that differs from its
/// base is marked with its direction, and its name is its composition
/// ([`modifier_label`](modified_stats::modifier_label)).
pub fn skill_band(stats: &ModifiedStats) -> impl IntoView {
    let cards = registry::use_cards();
    let sections: Vec<_> = stats
        .skills
        .iter()
        .map(|(skill, modified)| {
            let glyph = glyph::for_skill(*skill);
            let value = modified.total();
            let name = modified_stats::modifier_label(names::skill_name(*skill), modified, cards)
                .unwrap_or_else(|| format!("{} {value}", glyph.name));
            let class = format!(
                "skill-band-section skill-band-section--{} {}",
                glyph.token,
                modified_stats::modifier_class(modified)
            );
            view! {
                <div class=class role="img" title=name.clone() aria-label=name>
                    // The section's title names the glyph and the value both.
                    {glyph::untitled(glyph)}
                    <span class="skill-band-value">{value}</span>
                </div>
            }
        })
        .collect();
    view! { <div class="skill-band">{sections}</div> }
}

/// The stat ledger beside the investigator card: what the printed card can't
/// show, one named row each.
///
/// The rows are health and sanity, resources with the Gain resource control,
/// clues, the `actions` they have left as pips, and their status. The skills
/// are the [`skill_band`]'s.
///
/// Health and sanity read as what remains of the modified maximum in `stats`
/// (`health 7/9` with 2 damage).
pub fn stat_ledger(
    inv: &Investigator,
    stats: &ModifiedStats,
    actions: &ActionsAvailable,
) -> impl IntoView {
    let health = remaining_view("Maximum health", &stats.max_health, inv.damage());
    let sanity = remaining_view("Maximum sanity", &stats.max_sanity, inv.horror());
    let pips = action_pips(actions);
    view! {
        <dl class="inv-ledger">
            <div class="inv-stat inv-hp"><dt>"Health"</dt>{health}</div>
            <div class="inv-stat inv-san"><dt>"Sanity"</dt>{sanity}</div>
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
        </dl>
    }
}

/// One pip per action left: the standard ones, then the additional ones any
/// action can use, then the restricted ones.
///
/// An additional action's pip is cyan, with a hole if the action is restricted,
/// and hovers as what the action is for. A standard one has no hover, only a
/// name for assistive technology.
fn action_pips(actions: &ActionsAvailable) -> impl IntoView {
    let standard = (0..actions.standard)
        .map(|_| view! { <span class="pip" role="img" aria-label="Standard action"></span> });
    let additional = |class: &'static str, name: String| {
        view! { <span class=class role="img" title=name.clone() aria-label=name></span> }
    };
    let unrestricted = (0..actions.unrestricted).map(|_| {
        additional(
            "pip pip--additional",
            "Additional action: used before your standard actions".to_owned(),
        )
    });
    let restricted = actions.restricted.iter().map(|restriction| {
        additional(
            "pip pip--additional pip--restricted",
            format!(
                "Additional action: {}",
                names::restriction_words(restriction)
            ),
        )
    });
    (
        standard.collect::<Vec<_>>(),
        unrestricted.chain(restricted).collect::<Vec<_>>(),
    )
}

/// What remains of `maximum` after `lost`, as the ledger's value. A maximum
/// that differs from its base is marked with its direction, and its
/// title is the composition, under `name`.
fn remaining_view(name: &str, maximum: &ModifierBreakdown, lost: u8) -> impl IntoView {
    let total = maximum.total();
    let remaining = (total - i32::from(lost)).max(0);
    let title = modified_stats::modifier_label(name, maximum, registry::use_cards());
    view! {
        <dd class=modified_stats::modifier_class(maximum) title=title>
            {format!("{remaining}/{total}")}
        </dd>
    }
}
