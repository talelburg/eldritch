//! Visual rendering of enemies for the web client.
//!
//! Enemies are a distinct data source — the `Enemy` state struct carries stats
//! *and* live state, while its traits and text stay on the printed card — so
//! they get a dedicated `EnemyCard` tile rather than reusing `Card` (which
//! is built around registry lookup + a `CardInPlay`). On the board it is its
//! card image, with its damage as a corner badge, falling back to a tile that
//! shares the card CSS / chip vocabulary; its hover popover shows the image at
//! native size, falling back to the whole card.

use game_core::engine::OptionTarget;
use game_core::state::Enemy;
use leptos::prelude::*;

use crate::badge::{self, Badge, BadgeKind, SlotHovers};
use crate::card_image::{CardImage, Frame};
use crate::interaction;
use crate::popover::{Hover, Popover, TextPopover};
use crate::{card, registry};

/// What the three numbers on an enemy's tile are, in order.
const STATS_IN_WORDS: &str = "fight · health · evade";

/// Combat stat chips for an enemy: fight, evade, health (damage/max), attack
/// (damage + horror), in that order.
#[must_use]
pub fn enemy_stat_chips(enemy: &Enemy) -> Vec<String> {
    vec![
        format!("fight {}", enemy.fight),
        format!("evade {}", enemy.evade),
        format!("health {}/{}", enemy.damage, enemy.max_health),
        format!(
            "attack: {} dmg · {} hor",
            enemy.attack_damage, enemy.attack_horror
        ),
    ]
}

/// Keyword / victory chips present on an enemy: `"Hunter"`, `"Retaliate"`,
/// `"Victory {n}"` — only those that apply, in that order.
#[must_use]
pub fn enemy_keyword_chips(enemy: &Enemy) -> Vec<String> {
    let mut chips = Vec::new();
    if enemy.hunter {
        chips.push("Hunter".to_string());
    }
    if enemy.retaliate {
        chips.push("Retaliate".to_string());
    }
    if let Some(n) = enemy.victory {
        chips.push(format!("Victory {n}"));
    }
    chips
}

/// An engaged enemy's whole card: stats and live state from the `Enemy` state
/// struct, traits and ability text from its printed card, looked up by code
/// via the registry. Red-bordered (`card--enemy`), with the `card--exhausted`
/// dim the asset cards use. Display-only: what [`EnemyCard`]'s popover shows.
fn enemy_face(enemy: &Enemy) -> impl IntoView {
    let meta = (registry::use_cards().metadata_for)(&enemy.code);
    let traits = match meta {
        Some(m) if !m.traits.is_empty() => format!("{}.", m.traits.join(". ")),
        _ => String::new(),
    };
    let text_view = meta
        .and_then(|m| m.text.as_deref())
        .map(|t| card::render_segments(card::parse_card_text(t)));
    let exhausted_badge = enemy
        .exhausted
        .then(|| view! { <span class="card-exhausted">"Exhausted"</span> });
    let stat_views: Vec<_> = enemy_stat_chips(enemy)
        .into_iter()
        .map(|s| view! { <span class="chip chip--enemy-stat">{s}</span> })
        .collect();
    let keyword_views: Vec<_> = enemy_keyword_chips(enemy)
        .into_iter()
        .map(|s| view! { <span class="chip chip--keyword">{s}</span> })
        .collect();
    let root_class = card::exhaustible_class("card card--enemy", enemy.exhausted);
    view! {
        <div class=root_class>
            <div class="card-head">
                <span class="card-name">{enemy.name.clone()}</span>
                {exhausted_badge}
            </div>
            <div class="card-traits">{traits}</div>
            <div class="card-text">{text_view}</div>
            <div class="card-footer enemy-stats">
                {stat_views}
                {keyword_views}
            </div>
        </div>
    }
}

/// One engaged enemy in its investigator's threat area, as its card image with
/// the damage on it as a corner badge, and the image at native size in its
/// hover popover. Exhausted, its slot is `.card-slot--exhausted`, turned as an
/// exhausted card in play is. Its image falls back to a tile (its name, its
/// fight, health and evade, and the damage on it) and the hover's to the whole
/// card. The damage badge and the tile's stats open popovers of their own in
/// its place, rendered in the slot, outside the turned image and the faded
/// tile. The slot glows and opens a context menu of its offered actions
/// (Fight / Evade) when the live prompt anchors any to it.
#[expect(
    clippy::needless_pass_by_value,
    reason = "Leptos `#[component]` takes `enemy` by value into its owned props struct"
)]
#[component]
pub fn EnemyCard(enemy: Enemy) -> impl IntoView {
    let pending = interaction::pending_options_untracked();
    let menu_opts = interaction::options_for(&pending, &OptionTarget::Enemy(enemy.id));
    let actionable = !menu_opts.is_empty();
    let open = RwSignal::new(None::<(i32, i32)>);
    let hover = Hover::beside_menu(open);
    let hovers = SlotHovers::new(hover);
    let stats_hover = Hover::new();
    let face = enemy.clone();
    let tile_class = card::exhaustible_class("tile card--enemy", enemy.exhausted);
    let image = CardImage::front(&enemy.code);
    let badge = Badge::new(BadgeKind::Damage, enemy.damage);
    let stats = format!(
        "{}\u{b7}{}\u{b7}{}",
        enemy.fight, enemy.max_health, enemy.evade
    );
    let damage = (enemy.damage > 0).then(|| {
        view! { <span class="chip chip--live">{format!("{} damage", enemy.damage)}</span> }
    });
    let tile = view! {
        <div class=tile_class>
            <div class="tile-head">
                <span class="tile-name">{enemy.name.clone()}</span>
            </div>
            <div class="tile-icons">
                <span
                    class="chip chip--enemy-stat"
                    role="group"
                    aria-label={STATS_IN_WORDS}
                    {..(stats_hover.handlers(), hover.closed_over())}
                >
                    {stats}
                </span>
                {enemy.exhausted.then(|| view! { <span class="tile-exhausted">"Exhausted"</span> })}
                {damage}
            </div>
        </div>
    };
    let badges = {
        let badge = badge.clone();
        move || badge.clone().into_iter().collect()
    };
    let in_slot = image.view_with_badges(Frame::Slot, badge.clone(), Some(hovers), tile);
    view! {
        <div
            class="card-slot"
            class:actionable={actionable}
            class:card-slot--exhausted={enemy.exhausted}
            {..hover.handlers()}
        >
            {in_slot}
            <Popover hover=hover>
                {image.view_with_badges(Frame::Hover, badge.clone(), None, enemy_face(&face))}
            </Popover>
            {badge::badge_popovers(badges, hovers)}
            <TextPopover hover=stats_hover text={STATS_IN_WORDS}/>
            {
                // wasm-only trigger + menu (web_sys / OutboundTx); host: empty,
                // `menu_opts` used above by `actionable` (no unused-var warning).
                #[cfg(target_arch = "wasm32")]
                actionable.then(|| interaction::menu_layer(menu_opts, open))
            }
        </div>
    }
}

#[cfg(test)]
mod tests {
    use game_core::test_support::{enemy, TEST_REGISTRIES};

    use super::*;

    #[test]
    fn stat_chips_in_order() {
        let e = enemy(1)
            .fight(3)
            .evade(2)
            .health(3)
            .damage(1)
            .attack_damage(2)
            .attack_horror(1)
            .mint(TEST_REGISTRIES, 1);
        assert_eq!(
            enemy_stat_chips(&e),
            vec![
                "fight 3".to_string(),
                "evade 2".to_string(),
                "health 1/3".to_string(),
                "attack: 2 dmg · 1 hor".to_string(),
            ]
        );
    }

    #[test]
    fn keyword_chips_only_when_present() {
        let e = enemy(1)
            .hunter()
            .retaliate()
            .victory(2)
            .mint(TEST_REGISTRIES, 1);
        assert_eq!(
            enemy_keyword_chips(&e),
            vec![
                "Hunter".to_string(),
                "Retaliate".to_string(),
                "Victory 2".to_string(),
            ]
        );
    }

    #[test]
    fn keyword_chips_empty_for_plain_enemy() {
        let e = enemy(2).mint(TEST_REGISTRIES, 1);
        assert!(enemy_keyword_chips(&e).is_empty());
    }
}
