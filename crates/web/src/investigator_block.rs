//! The dock's investigator block: their card image, their skill band and
//! their stat ledger.
//!
//! The card image is landscape, with the damage and horror on the investigator
//! as badges, the skill band beneath it, and the stat ledger beside them. The
//! block's deck, discard and End turn are the panel's own (`board.rs`).

use card_dsl::dsl::HarmKind;
use game_core::card_registry::CardRegistry;
use game_core::engine::modified_value::ModifierBreakdown;
use game_core::engine::{ActionsAvailable, HarmAmount, OptionTarget};
use game_core::state::investigator::Investigator;
use game_core::state::CardInPlay;
use leptos::prelude::*;

use crate::assigned_harm::CardDeal;
use crate::badge::{Badge, BadgeKind};
use crate::card;
use crate::controls::AnchoredControl;
use crate::glyph;
use crate::modified_stats::{self, ModifiedStats};
use crate::popover::{Hover, Popover, TextPopover};
use crate::{composition, interaction, names, registry};

/// The investigator card as their card image, the front, with the image at
/// native size in its hover popover. The slot's image falls back to the
/// tile, and the hover's to the whole [`Card`](crate::card::Card). The skills
/// are the [`skill_band`]'s beneath it, image or not.
///
/// The damage and horror on them are badges on both images, as on an asset,
/// each giving the `max_health` or `max_sanity` it counts towards; the
/// fallbacks give both themselves. `deal` is their card's part in the deals in
/// progress: the badges count what is assigned to them too ([`Badge::harm`]),
/// with steppers while this account can assign them more.
///
/// Like [`InPlayCardView`](crate::card::InPlayCardView), it reads
/// `PendingOptions` and, via the card's `CardInstance` anchor, glows and
/// offers an Activate / Trigger menu: a reaction on the investigator card
/// (Roland Banks 01001's) anchors there.
#[component]
pub fn InvestigatorCardView(
    instance: CardInPlay,
    max_health: ModifierBreakdown,
    max_sanity: ModifierBreakdown,
    deal: CardDeal,
) -> impl IntoView {
    let code = instance.code.clone();
    let pending = interaction::pending_options_untracked();
    let menu_opts =
        interaction::options_for(&pending, &OptionTarget::CardInstance(instance.instance_id));
    let actionable = !menu_opts.is_empty();
    let open = RwSignal::new(None::<(i32, i32)>);
    let hover = Hover::beside_menu(open);
    let tile = card::card_tile(&code, Some(&instance));
    let cards = registry::use_cards();
    let placed = HarmAmount::new(instance.accumulated_damage, instance.accumulated_horror);
    let badges = move |assigned: HarmAmount| {
        [
            harm_badge(HarmKind::Damage, placed, assigned, &max_health, cards),
            harm_badge(HarmKind::Horror, placed, assigned, &max_sanity, cards),
        ]
        .into_iter()
        .flatten()
        .collect()
    };
    view! {
        <div class="card-slot" class:actionable={actionable} {..hover.handlers()}>
            {card::dealt_image_with_popover(code, badges, tile, instance, deal, hover)}
            {
                // wasm-only Activate/Trigger trigger + menu (web_sys / OutboundTx).
                #[cfg(target_arch = "wasm32")]
                actionable.then(|| interaction::menu_layer(menu_opts, open))
            }
        </div>
    }
}

/// The badge for the `kind` of harm on an investigator, `placed` already and
/// `assigned` to them, `None` for neither. With none assigned it says what
/// `maximum` it counts towards, their maximum health for damage or sanity for
/// horror: *"2 damage out of 9 maximum health"*.
///
/// A maximum that differs from its base is explained by its composition, as
/// rows and in the badge's name ([`Badge::explained`]).
fn harm_badge(
    kind: HarmKind,
    placed: HarmAmount,
    assigned: HarmAmount,
    maximum: &ModifierBreakdown,
    cards: &CardRegistry,
) -> Option<Badge> {
    let stat = match kind {
        HarmKind::Damage => "health",
        HarmKind::Horror => "sanity",
    };
    let name = format!("maximum {stat}");
    let text = format!(
        "{} {} out of {} {name}",
        placed.of(kind),
        BadgeKind::from(kind).noun(),
        maximum.total()
    );
    let badge = Badge::harm(kind, placed, assigned, text)?;
    match modified_stats::modifier_list(maximum, cards) {
        Some(list) if !badge.is_assigned() => {
            let composition = composition::composition(&name, "Printed", maximum, cards);
            Some(badge.explained(composition.rows, &list))
        }
        _ => Some(badge),
    }
}

/// The skill band beneath the investigator card, one section per skill.
///
/// Four equal sections, willpower, intellect, combat and agility, each on its
/// skill's colour with its glyph and value, named for both (`willpower 3`).
/// The values are the modified ones (`stats`). One that differs from its
/// base is marked with its direction, and its name is its composition
/// ([`modifier_label`](modified_stats::modifier_label)).
///
/// Every section, modified or not, hovers to its value's
/// [`Composition`](composition::Composition), in a popover rendered beside the
/// section rather than in it.
pub fn skill_band(stats: &ModifiedStats) -> impl IntoView {
    let cards = registry::use_cards();
    let sections: Vec<_> = stats
        .skills
        .iter()
        .map(|(skill, modified)| {
            let glyph = glyph::for_skill(*skill);
            let value = modified.total();
            let skill_name = names::skill_name(*skill);
            let name = modified_stats::modifier_label(skill_name, modified, cards)
                .unwrap_or_else(|| format!("{} {value}", glyph.name));
            let composition = composition::composition(skill_name, "Printed", modified, cards);
            let hover = Hover::new();
            let class = format!(
                "skill-band-section skill-band-section--{} {}",
                glyph.token,
                modified_stats::modifier_class(modified)
            );
            view! {
                <div class=class role="img" aria-label={name} {..hover.handlers()}>
                    {glyph::untitled(glyph)}
                    <span class="skill-band-value">{value}</span>
                </div>
                <Popover hover=hover>{composition::view(composition.clone())}</Popover>
            }
        })
        .collect();
    view! { <div class="skill-band">{sections}</div> }
}

/// The stat ledger beside the investigator card: what the printed card can't
/// show, one named row each.
///
/// The rows are resources with the Gain resource control, clues, the `actions`
/// they have left as pips, and their status. The skills are the
/// [`skill_band`]'s, and damage and horror are badges on the card.
pub fn stat_ledger(inv: &Investigator, actions: &ActionsAvailable) -> impl IntoView {
    let pips = action_pips(actions);
    view! {
        <dl class="inv-ledger">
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
/// and opens a popover of what the action is for, beside the pip rather than in
/// it, where the hole's mask would cut it away. A standard one has no hover,
/// only a name for assistive technology.
fn action_pips(actions: &ActionsAvailable) -> impl IntoView {
    let standard = (0..actions.standard)
        .map(|_| view! { <span class="pip" role="img" aria-label="Standard action"></span> });
    let additional = |class: &'static str, name: String| {
        let hover = Hover::new();
        view! {
            <span class=class role="img" aria-label=name.clone() {..hover.handlers()}></span>
            <TextPopover hover=hover text=name/>
        }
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

#[cfg(test)]
mod tests {
    use game_core::engine::modified_value::{Contribution, ContributionSource};
    use game_core::state::{CardCode, CardInstanceId};

    use super::*;

    /// The badge for `lost` damage on an investigator printed with 9 health,
    /// which Beat Cop 01018 changes by each of `deltas`. No printed card
    /// changes a maximum, so the breakdown is made up.
    fn damage_badge(lost: u8, assigned: u8, deltas: &[i8]) -> Option<Badge> {
        let maximum = ModifierBreakdown {
            base: 9,
            substitution: None,
            contributions: deltas
                .iter()
                .map(|&delta| Contribution {
                    source: ContributionSource::Card {
                        code: CardCode::new("01018"),
                        instance: Some(CardInstanceId(1)),
                    },
                    delta,
                })
                .collect(),
        };
        harm_badge(
            HarmKind::Damage,
            HarmAmount::new(lost, 0),
            HarmAmount::new(assigned, 0),
            &maximum,
            &cards::TEST_REGISTRY,
        )
    }

    /// What `badge`'s popover says, its name, and the rows under what it says.
    fn read(badge: &Badge) -> (&str, &str, Vec<(String, String)>) {
        let rows = badge
            .rows()
            .iter()
            .map(|row| (row.label.to_string(), row.amount.to_string()))
            .collect();
        (badge.text(), badge.name(), rows)
    }

    fn rows(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter()
            .map(|&(label, amount)| (label.to_owned(), amount.to_owned()))
            .collect()
    }

    #[test]
    fn damage_is_stated_out_of_the_maximum() {
        let badge = damage_badge(2, 0, &[]).expect("a badge");
        let text = "2 damage out of 9 maximum health";
        assert_eq!(read(&badge), (text, text, rows(&[])));
    }

    #[test]
    fn a_changed_maximum_is_explained_in_rows_and_in_the_badges_name() {
        let badge = damage_badge(2, 0, &[1]).expect("a badge");
        assert_eq!(
            read(&badge),
            (
                "2 damage out of 10 maximum health",
                "2 damage out of 10 maximum health (printed 9, Beat Cop +1)",
                rows(&[("Printed", "9"), ("Beat Cop", "+1")])
            )
        );
    }

    #[test]
    fn damage_beyond_the_maximum_is_stated_in_full() {
        let badge = damage_badge(9, 0, &[-1]).expect("a badge");
        assert_eq!(
            read(&badge),
            (
                "9 damage out of 8 maximum health",
                "9 damage out of 8 maximum health (printed 9, Beat Cop -1)",
                rows(&[("Printed", "9"), ("Beat Cop", "-1")])
            )
        );
    }

    #[test]
    fn while_damage_is_assigned_a_changed_maximum_is_left_out() {
        let badge = damage_badge(2, 1, &[1]).expect("a badge");
        let text = "2 damage placed, 1 assigned";
        assert_eq!(read(&badge), (text, text, rows(&[])));
    }

    #[test]
    fn no_damage_is_no_badge_even_under_a_changed_maximum() {
        assert_eq!(damage_badge(0, 0, &[1]), None);
    }
}
