//! Corner badges: the live state on a card image — the uses, damage, horror,
//! clues, doom and resources on it — each kind a small number in its own
//! corner and colour, laid over the image.
//!
//! A count of zero has no badge. Each kind keeps one corner on every card that
//! shows it, so an act's clues sit where an asset's clues do:
//!
//! | corner       | kinds                       |
//! |--------------|-----------------------------|
//! | top left     | resources                   |
//! | top right    | clues, doom, uses (stacked) |
//! | bottom left  | damage                      |
//! | bottom right | horror                      |
//!
//! Damage and horror sit where a card prints its health and sanity. Theirs also
//! count what is assigned to the card and not yet placed, in a dashed rim
//! ([`Badge::harm`]). The view, [`corner_badges`], is an overlay to place inside
//! a `position: relative` box the size of the card image (`style.css`).

use card_dsl::dsl::HarmKind;
use game_core::engine::HarmAmount;
use game_core::state::{CardInPlay, UseKind};
use leptos::prelude::*;

use crate::popover::Hover;

/// What a badge counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeKind {
    /// Uses on an asset (ammo, charges, secrets, supplies).
    Uses,
    Damage,
    Horror,
    Clues,
    Doom,
    Resources,
}

impl From<HarmKind> for BadgeKind {
    fn from(kind: HarmKind) -> Self {
        match kind {
            HarmKind::Damage => Self::Damage,
            HarmKind::Horror => Self::Horror,
        }
    }
}

/// A corner of a card image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    /// Every corner, in the order the overlay lays them out.
    const ALL: [Self; 4] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];

    pub(crate) fn class(self) -> &'static str {
        match self {
            Self::TopLeft => "corner-badges corner-badges--tl",
            Self::TopRight => "corner-badges corner-badges--tr",
            Self::BottomLeft => "corner-badges corner-badges--bl",
            Self::BottomRight => "corner-badges corner-badges--br",
        }
    }
}

impl BadgeKind {
    /// The corner every badge of this kind sits in.
    #[must_use]
    pub fn corner(self) -> Corner {
        match self {
            Self::Resources => Corner::TopLeft,
            Self::Clues | Self::Doom | Self::Uses => Corner::TopRight,
            Self::Damage => Corner::BottomLeft,
            Self::Horror => Corner::BottomRight,
        }
    }

    /// The kind's class, which sets its colour.
    fn class(self) -> &'static str {
        match self {
            Self::Uses => "corner-badge corner-badge--uses",
            Self::Damage => "corner-badge corner-badge--damage",
            Self::Horror => "corner-badge corner-badge--horror",
            Self::Clues => "corner-badge corner-badge--clues",
            Self::Doom => "corner-badge corner-badge--doom",
            Self::Resources => "corner-badge corner-badge--resources",
        }
    }

    /// What one of the kind is called, in a badge's title ("2 damage").
    pub(crate) fn noun(self) -> &'static str {
        match self {
            Self::Uses => "uses",
            Self::Damage => "damage",
            Self::Horror => "horror",
            Self::Clues => "clues",
            Self::Doom => "doom",
            Self::Resources => "resources",
        }
    }
}

/// One badge: a kind, its count, and the title that says what the count is
/// ("2 supplies").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Badge {
    kind: BadgeKind,
    value: u8,
    title: String,
    /// Some of the count is only assigned.
    assigned: bool,
}

impl Badge {
    /// A badge of `value` `kind`, or `None` for zero, which has no badge.
    #[must_use]
    pub fn new(kind: BadgeKind, value: u8) -> Option<Self> {
        Self::titled(kind, value, format!("{value} {}", kind.noun()))
    }

    /// A uses badge, titled with the pool's own word ("2 supplies").
    #[must_use]
    pub fn uses(kind: UseKind, value: u8) -> Option<Self> {
        Self::titled(
            BadgeKind::Uses,
            value,
            format!("{value} {}", use_kind_label(kind)),
        )
    }

    /// The 0 a card shows for `kind` while it has none and some can be assigned
    /// to it.
    #[must_use]
    pub fn nothing_yet(kind: BadgeKind) -> Self {
        Self {
            kind,
            value: 0,
            title: format!("0 {}", kind.noun()),
            assigned: false,
        }
    }

    /// A badge of `value` `kind` that says `title`, or `None` for zero.
    pub(crate) fn titled(kind: BadgeKind, value: u8, title: String) -> Option<Self> {
        (value > 0).then_some(Self {
            kind,
            value,
            title,
            assigned: false,
        })
    }

    /// The badge for a card's `kind` of harm, `None` for none: what is `placed`
    /// on the card plus what is `assigned` to it, as one number.
    ///
    /// While any is assigned it says how much is which (*"2 damage placed, 1
    /// assigned"*), and otherwise `placed_title`. Every damage and horror badge
    /// that can count assigned harm is made here.
    #[must_use]
    pub fn harm(
        kind: HarmKind,
        placed: HarmAmount,
        assigned: HarmAmount,
        placed_title: String,
    ) -> Option<Self> {
        let (placed, assigned) = (placed.of(kind), assigned.of(kind));
        let kind = BadgeKind::from(kind);
        if assigned == 0 {
            return Self::titled(kind, placed, placed_title);
        }
        Some(Self {
            kind,
            value: placed.saturating_add(assigned),
            title: format!("{placed} {} placed, {assigned} assigned", kind.noun()),
            assigned: true,
        })
    }

    /// What the badge counts.
    #[must_use]
    pub fn kind(&self) -> BadgeKind {
        self.kind
    }

    /// The count it shows.
    #[must_use]
    pub fn value(&self) -> u8 {
        self.value
    }

    /// Whether some of the count is only assigned, not yet placed.
    #[must_use]
    pub fn is_assigned(&self) -> bool {
        self.assigned
    }

    /// What it says under the pointer.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }
}

/// Display word for a uses pool. `UseKind` is `#[non_exhaustive]`, so a future
/// variant reads as the generic `"uses"`.
pub(crate) fn use_kind_label(kind: UseKind) -> &'static str {
    match kind {
        UseKind::Charges => "charges",
        UseKind::Ammo => "ammo",
        UseKind::Secrets => "secrets",
        UseKind::Supplies => "supplies",
        _ => "uses",
    }
}

/// The badges for the live state on a card in play: its uses, the damage and
/// horror on it or `assigned` to it, and the clues, doom and resources on it,
/// each non-zero count a badge.
#[must_use]
pub fn in_play_badges(inst: &CardInPlay, assigned: HarmAmount) -> Vec<Badge> {
    let placed = HarmAmount::new(inst.accumulated_damage, inst.accumulated_horror);
    let harm = |kind: HarmKind| {
        let title = format!("{} {}", placed.of(kind), BadgeKind::from(kind).noun());
        Badge::harm(kind, placed, assigned, title)
    };
    inst.uses
        .iter()
        .map(|(kind, n)| Badge::uses(*kind, *n))
        .chain([
            harm(HarmKind::Damage),
            harm(HarmKind::Horror),
            Badge::new(BadgeKind::Clues, inst.clues),
            Badge::new(BadgeKind::Doom, inst.doom),
            Badge::new(BadgeKind::Resources, inst.resources),
        ])
        .flatten()
        .collect()
}

/// `badges` laid over a card image, nothing for none.
///
/// A `.corner-badges` overlay per occupied corner holds its `.corner-badge`s
/// in the order given. Place it in a `position: relative` box the image fills.
/// `hover` is [`badge_view`]'s.
pub fn corner_badges(badges: &[Badge], hover: Option<Hover>) -> impl IntoView {
    Corner::ALL
        .into_iter()
        .filter_map(|corner| {
            let here: Vec<_> = badges
                .iter()
                .filter(|b| b.kind.corner() == corner)
                .map(|b| badge_view(b, hover))
                .collect();
            (!here.is_empty()).then(|| view! { <div class=corner.class()>{here}</div> })
        })
        .collect::<Vec<_>>()
}

/// One badge, wherever it is placed.
///
/// `hover`, for a badge on a card that opens a hover popover, is that card's:
/// its popover stays closed while the pointer is on the badge, so the badge's
/// own title can be read.
///
/// `style.css` decides which badges the pointer reaches: damage and horror, on
/// a card in a slot. It draws one that counts assigned harm in a dashed rim, and
/// a 0 faded.
pub fn badge_view(badge: &Badge, hover: Option<Hover>) -> impl IntoView {
    let shown = view! {
        <span
            class=badge.kind.class()
            class:corner-badge--assigned=badge.assigned
            class:corner-badge--zero={badge.value == 0}
            title=badge.title.clone()
        >
            {badge.value}
        </span>
    };
    match hover {
        Some(hover) => shown.add_any_attr(hover.closed_over()).into_any(),
        None => shown.into_any(),
    }
}

/// A card's badges that count assigned harm, laid over its slot beside its
/// image rather than on it, each where the image's badge would be.
///
/// They are the `assigned` badges and the `steppers` of the kinds its player
/// can assign to it now; nothing for neither.
///
/// Outside the image they stay up when it fails, in a row below the text in
/// its place, and stay upright on an exhausted card.
pub fn assigned_tokens(
    assigned: &[Badge],
    steppers: Vec<AnyView>,
    hover: Hover,
) -> Option<impl IntoView + use<>> {
    (!assigned.is_empty() || !steppers.is_empty()).then(|| {
        let tokens = corner_badges(assigned, Some(hover)).into_any();
        view! { <div class="assigned-tokens">{tokens}{steppers}</div> }
    })
}

#[cfg(test)]
mod tests {
    use game_core::state::{CardCode, CardInstanceId, InvestigatorId, Owner};

    use super::*;

    fn card() -> CardInPlay {
        CardInPlay::enter_play(
            CardCode::new("01006"),
            CardInstanceId(1),
            Owner::Investigator(InvestigatorId(1)),
        )
    }

    fn shown(badges: &[Badge]) -> Vec<(BadgeKind, u8)> {
        badges.iter().map(|b| (b.kind(), b.value())).collect()
    }

    #[test]
    fn a_card_with_nothing_on_it_has_no_badges() {
        assert!(in_play_badges(&card(), HarmAmount::default()).is_empty());
    }

    /// Roland's .38 Special 01006, "Uses (4 ammo)", fired once.
    #[test]
    fn uses_are_a_badge_titled_with_the_pools_word() {
        let mut gun = card();
        gun.uses.insert(UseKind::Ammo, 3);
        let badges = in_play_badges(&gun, HarmAmount::default());
        assert_eq!(shown(&badges), vec![(BadgeKind::Uses, 3)]);
        assert_eq!(badges[0].title, "3 ammo");
    }

    #[test]
    fn every_non_zero_count_is_a_badge_and_zero_is_none() {
        let mut inst = card();
        inst.uses.insert(UseKind::Supplies, 0);
        inst.accumulated_damage = 1;
        inst.accumulated_horror = 2;
        inst.clues = 0;
        inst.doom = 1;
        inst.resources = 4;
        assert_eq!(
            shown(&in_play_badges(&inst, HarmAmount::default())),
            vec![
                (BadgeKind::Damage, 1),
                (BadgeKind::Horror, 2),
                (BadgeKind::Doom, 1),
                (BadgeKind::Resources, 4),
            ]
        );
    }

    #[test]
    fn each_kind_keeps_one_corner() {
        let corners: Vec<_> = [
            BadgeKind::Uses,
            BadgeKind::Damage,
            BadgeKind::Horror,
            BadgeKind::Clues,
            BadgeKind::Doom,
            BadgeKind::Resources,
        ]
        .into_iter()
        .map(BadgeKind::corner)
        .collect();
        assert_eq!(
            corners,
            vec![
                Corner::TopRight,
                Corner::BottomLeft,
                Corner::BottomRight,
                Corner::TopRight,
                Corner::TopRight,
                Corner::TopLeft,
            ]
        );
    }
}
