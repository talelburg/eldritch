//! Corner badges: the live state on a card image — the uses, damage, horror,
//! clues, doom and resources on it — each kind a small number in its own
//! corner and colour, laid over the image.
//!
//! A count of zero has no badge, but for the 0s of [`Badge::nothing_yet`] and
//! [`Badge::agenda_doom`]. Each kind keeps one corner on every card that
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
use game_core::engine::{board, HarmAmount};
use game_core::state::{CardInPlay, Enemy, GameState, UseKind};
use leptos::prelude::*;

use crate::composition::{self, Row};
use crate::popover::{self, Hover, Popover};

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

    /// What one of the kind is called, in a badge's words ("2 damage").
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

    /// Whether a badge of this kind counts harm.
    fn is_harm(self) -> bool {
        matches!(self, Self::Damage | Self::Horror)
    }
}

/// The doom the current agenda shows: its own, and all the doom in play, which
/// its threshold is compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgendaDoom {
    on_agenda: u8,
    in_play: u32,
}

impl AgendaDoom {
    /// The doom of `game`'s current agenda.
    #[must_use]
    pub fn of(game: &GameState) -> Self {
        Self {
            on_agenda: game.agenda_doom(),
            in_play: board::doom_in_play(game),
        }
    }

    /// The doom on the agenda itself.
    #[must_use]
    pub fn on_agenda(self) -> u8 {
        self.on_agenda
    }

    /// The total in words (*"6 in play"*), `None` when all of it is on the
    /// agenda.
    #[must_use]
    pub fn total(self) -> Option<String> {
        (self.in_play != u32::from(self.on_agenda)).then(|| format!("{} in play", self.in_play))
    }
}

/// One badge: a kind, its count, and the words that say what the count is
/// ("2 supplies").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Badge {
    kind: BadgeKind,
    value: u8,
    text: String,
    name: String,
    rows: Vec<Row>,
    /// Some of the count is only assigned.
    assigned: bool,
}

impl Badge {
    /// A badge of `value` `kind`, or `None` for zero, which has no badge.
    #[must_use]
    pub fn new(kind: BadgeKind, value: u8) -> Option<Self> {
        Self::counting(kind, value, format!("{value} {}", kind.noun()))
    }

    /// A uses badge, in the pool's own word ("2 supplies").
    #[must_use]
    pub fn uses(kind: UseKind, value: u8) -> Option<Self> {
        Self::counting(
            BadgeKind::Uses,
            value,
            format!("{value} {}", use_kind_label(kind)),
        )
    }

    /// The 0 a card shows for `kind` while it has none and some can be assigned
    /// to it.
    #[must_use]
    pub fn nothing_yet(kind: BadgeKind) -> Self {
        Self::saying(kind, 0, format!("0 {}", kind.noun()))
    }

    /// The current agenda's doom badge: the doom on the agenda, saying how much
    /// is in play altogether when that is more (*"4 doom, 6 in play"*).
    ///
    /// It is a 0 for an agenda with none while another card holds some, and
    /// `None` with no doom in play.
    #[must_use]
    pub fn agenda_doom(doom: AgendaDoom) -> Option<Self> {
        let AgendaDoom { on_agenda, in_play } = doom;
        let text = match doom.total() {
            Some(total) => format!("{on_agenda} doom, {total}"),
            None => format!("{on_agenda} doom"),
        };
        (in_play > 0).then(|| Self::saying(BadgeKind::Doom, on_agenda, text))
    }

    /// A badge of `value` `kind` that says `text`, or `None` for zero.
    fn counting(kind: BadgeKind, value: u8, text: String) -> Option<Self> {
        (value > 0).then(|| Self::saying(kind, value, text))
    }

    /// A badge of `value` `kind`, zero included, that says and is named `text`.
    fn saying(kind: BadgeKind, value: u8, text: String) -> Self {
        Self {
            kind,
            value,
            name: text.clone(),
            text,
            rows: Vec::new(),
            assigned: false,
        }
    }

    /// The badge for a card's `kind` of harm, `None` for none: what is `placed`
    /// on the card plus what is `assigned` to it, as one number.
    ///
    /// While any is assigned it says how much is which (*"2 damage placed, 1
    /// assigned"*), and otherwise `placed_text`. Every damage and horror badge
    /// that can count assigned harm is made here.
    #[must_use]
    pub fn harm(
        kind: HarmKind,
        placed: HarmAmount,
        assigned: HarmAmount,
        placed_text: String,
    ) -> Option<Self> {
        let (placed, assigned) = (placed.of(kind), assigned.of(kind));
        let kind = BadgeKind::from(kind);
        if assigned == 0 {
            return Self::counting(kind, placed, placed_text);
        }
        let text = format!("{placed} {} placed, {assigned} assigned", kind.noun());
        Some(Self {
            assigned: true,
            ..Self::saying(kind, placed.saturating_add(assigned), text)
        })
    }

    /// This badge with a composition explaining a number in its words: its
    /// `rows` beneath them, and `in_words` after them in its name, in
    /// parentheses.
    #[must_use]
    pub fn explained(self, rows: Vec<Row>, in_words: &str) -> Self {
        Self {
            name: format!("{} ({in_words})", self.text),
            rows,
            ..self
        }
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
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The rows beneath its [`text`](Self::text), explaining a number in it,
    /// none for most badges.
    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Its accessible name: its text, with what its rows say in words.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Display word for a uses pool.
pub(crate) fn use_kind_label(kind: UseKind) -> &'static str {
    match kind {
        UseKind::Charges => "charges",
        UseKind::Ammo => "ammo",
        UseKind::Secrets => "secrets",
        UseKind::Supplies => "supplies",
    }
}

/// The badges for the live state on a card in play: its uses, the damage and
/// horror on it or `assigned` to it, and the clues, doom and resources on it,
/// each non-zero count a badge.
#[must_use]
pub fn in_play_badges(inst: &CardInPlay, assigned: HarmAmount) -> Vec<Badge> {
    let placed = HarmAmount::new(inst.accumulated_damage, inst.accumulated_horror);
    let harm = |kind: HarmKind| {
        let text = format!("{} {}", placed.of(kind), BadgeKind::from(kind).noun());
        Badge::harm(kind, placed, assigned, text)
    };
    inst.uses
        .iter()
        .map(|(kind, n)| Badge::uses(*kind, *n))
        .chain([
            harm(HarmKind::Damage),
            harm(HarmKind::Horror),
            Badge::new(BadgeKind::Clues, inst.clues),
            Badge::new(BadgeKind::Doom, inst.in_play.doom),
            Badge::new(BadgeKind::Resources, inst.resources),
        ])
        .flatten()
        .collect()
}

/// The badges for the live state on an enemy: the damage and the doom on it,
/// each non-zero count a badge.
#[must_use]
pub fn enemy_badges(enemy: &Enemy) -> Vec<Badge> {
    [
        Badge::new(BadgeKind::Damage, enemy.damage),
        Badge::new(BadgeKind::Doom, enemy.in_play.doom),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// `badges` laid over a card image, nothing for none.
///
/// A `.corner-badges` overlay per occupied corner holds its `.corner-badge`s
/// in the order given. Place it in a `position: relative` box the image fills.
/// `hovers` is [`badge_view`]'s.
pub fn corner_badges(badges: &[Badge], hovers: Option<SlotHovers>) -> impl IntoView {
    Corner::ALL
        .into_iter()
        .filter_map(|corner| {
            let here: Vec<_> = badges
                .iter()
                .filter(|b| b.kind.corner() == corner)
                .map(|b| badge_view(b, hovers))
                .collect();
            (!here.is_empty()).then(|| view! { <div class=corner.class()>{here}</div> })
        })
        .collect::<Vec<_>>()
}

/// The hovers of a card in a slot: the card's own, and one for each badge on it
/// that opens a popover: damage and horror, and on the agenda doom. A slot
/// shows each kind once, on the image or beside it.
#[derive(Debug, Clone, Copy)]
pub struct SlotHovers {
    card: Hover,
    damage: Hover,
    horror: Hover,
    doom: Option<Hover>,
}

impl SlotHovers {
    /// The hovers of the card whose own is `card`, the pointer on no badge. Its
    /// doom badge, if it has one, opens no popover.
    #[must_use]
    pub fn new(card: Hover) -> Self {
        Self {
            card,
            damage: Hover::new(),
            horror: Hover::new(),
            doom: None,
        }
    }

    /// The hovers of the agenda whose own is `card`: its doom badge opens a
    /// popover too.
    #[must_use]
    pub fn of_agenda(card: Hover) -> Self {
        Self {
            doom: Some(Hover::new()),
            ..Self::new(card)
        }
    }

    /// The card's own hover.
    #[must_use]
    pub fn card(self) -> Hover {
        self.card
    }

    /// The hover of the card's badge of `kind`, `None` for a badge that opens
    /// no popover.
    fn of(self, kind: BadgeKind) -> Option<Hover> {
        match kind {
            BadgeKind::Damage => Some(self.damage),
            BadgeKind::Horror => Some(self.horror),
            BadgeKind::Doom => self.doom,
            BadgeKind::Uses | BadgeKind::Clues | BadgeKind::Resources => None,
        }
    }
}

/// The popovers of the badges of a card in a slot that open one
/// ([`SlotHovers`]), whose badges now are `badges`: what a badge says, over the
/// rows explaining it.
///
/// They go in the slot, beside its image: on an exhausted card the image and
/// the badges on it are turned, and would turn a popover inside them.
pub fn badge_popovers(
    badges: impl Fn() -> Vec<Badge> + Clone + Send + Sync + 'static,
    hovers: SlotHovers,
) -> impl IntoView {
    [BadgeKind::Damage, BadgeKind::Horror, BadgeKind::Doom]
        .into_iter()
        .filter_map(|kind| Some((kind, hovers.of(kind)?)))
        .map(|(kind, hover)| {
            let badges = badges.clone();
            let badge = move || {
                let shown = badges().into_iter().find(|badge| badge.kind == kind);
                shown.unwrap_or_else(|| Badge::nothing_yet(kind))
            };
            view! {
                <Popover hover=hover>
                    {
                        let Badge { text, rows, .. } = badge();
                        let rows = (!rows.is_empty()).then(|| composition::rows_view(rows));
                        view! { {popover::text_line(text)} {rows} }
                    }
                </Popover>
            }
        })
        .collect::<Vec<_>>()
}

/// One badge, wherever it is placed.
///
/// `hovers`, for a badge on a card in a slot, is that card's: while the pointer
/// is on a badge that opens a popover, that popover ([`badge_popovers`]) is open
/// in place of the card's.
///
/// A damage or horror badge, and any other that opens a popover, is an image to
/// assistive technology, named by [`Badge::name`]; the rest say their text in a
/// native `title`.
///
/// `style.css` decides which badges the pointer reaches: damage and horror on a
/// card in a slot, and doom on the agenda's. It draws one that counts assigned
/// harm in a dashed rim, and a 0 faded.
pub fn badge_view(badge: &Badge, hovers: Option<SlotHovers>) -> impl IntoView {
    let hovers = hovers.and_then(|hovers| Some((hovers.of(badge.kind)?, hovers.card)));
    let named = badge.kind.is_harm() || hovers.is_some();
    let shown = view! {
        <span
            class=badge.kind.class()
            class:corner-badge--assigned=badge.assigned
            class:corner-badge--zero={badge.value == 0}
            role=named.then_some("img")
            aria-label=named.then(|| badge.name.clone())
            title=(!named).then(|| badge.text.clone())
        >
            {badge.value}
        </span>
    };
    match hovers {
        Some((own, card)) => shown
            .add_any_attr((own.handlers(), card.closed_over()))
            .into_any(),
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
    hovers: SlotHovers,
) -> Option<impl IntoView + use<>> {
    (!assigned.is_empty() || !steppers.is_empty()).then(|| {
        let tokens = corner_badges(assigned, Some(hovers)).into_any();
        view! { <div class="assigned-tokens">{tokens}{steppers}</div> }
    })
}

#[cfg(test)]
mod tests {
    use card_dsl::card_data::CardCode;
    use game_core::state::{CardInstanceId, InvestigatorId, Owner};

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
    fn uses_are_a_badge_in_the_pools_word() {
        let mut gun = card();
        gun.uses.insert(UseKind::Ammo, 3);
        let badges = in_play_badges(&gun, HarmAmount::default());
        assert_eq!(shown(&badges), vec![(BadgeKind::Uses, 3)]);
        assert_eq!(badges[0].text(), "3 ammo");
    }

    #[test]
    fn every_non_zero_count_is_a_badge_and_zero_is_none() {
        let mut inst = card();
        inst.uses.insert(UseKind::Supplies, 0);
        inst.accumulated_damage = 1;
        inst.accumulated_horror = 2;
        inst.clues = 0;
        inst.in_play.doom = 1;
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
