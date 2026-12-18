//! Spatial board map: positioned location-container nodes with drawn connection
//! lines.
//!
//! Read-only; a pure derivation of `GameState`. The map and its layout helpers
//! live here; `board.rs` calls `location_map`.

use std::collections::{BTreeMap, BTreeSet};

use card_dsl::card_data::{CardKind, CardMetadata};
use cards::codes;
use cards::impls::{attic, cellar, parlor};
use game_core::card_registry::CardRegistry;
use game_core::engine::{ChoiceOption, HarmAmount, OptionTarget};
use game_core::state::{CardCode, CardInPlay, Enemy, GameState, Location, LocationId};
use leptos::attr::Attribute;
use leptos::prelude::*;

use crate::badge::{in_play_badges, Badge, BadgeKind};
use crate::card_image::{CardImage, Frame};
use crate::interaction;
use crate::popover::{Hover, Popover, TextPopover};
use crate::prompt_layout::OpenTabSignal;
use crate::{card, names, registry};

/// Authored grid cell `(col, row)` for a known location code — the layout the
/// client ships for scenarios it knows. The Gathering: the Study sits isolated
/// to the left; the Hallway is the hub, with the Attic above, the Parlor below,
/// and the Cellar to its right. Codes without an authored cell return `None` and
/// are placed by the fallback in [`layout_positions`].
pub(crate) fn location_grid_pos(code: &CardCode) -> Option<(u16, u16)> {
    AUTHORED_CELLS
        .iter()
        .find_map(|(authored, cell)| (authored == code).then_some(*cell))
}

/// The authored `(col, row)` cell of each location [`location_grid_pos`]
/// knows. A table rather than a `match`: a [`CardCode`] constant can't be a
/// pattern.
const AUTHORED_CELLS: [(CardCode, (u16, u16)); 5] = [
    (codes::STUDY, (0, 1)),   // isolated
    (codes::HALLWAY, (2, 1)), // the hub
    (attic::CODE, (2, 0)),
    (cellar::CODE, (3, 1)),
    (parlor::CODE, (2, 2)),
];

/// Number of columns the fallback flows across before wrapping to a new row.
/// Generous — the fallback is a degraded path for scenarios without an authored
/// layout; authored cells stay well within this.
const FALLBACK_COLS: u16 = 6;

/// Resolve a `(col, row)` grid cell for every in-play location: its authored
/// cell from [`location_grid_pos`], or — for codes without one — the next free
/// cell in row-major order, skipping cells already taken (authored, or
/// assigned earlier in the walk). Deterministic in `locations` order, so the layout is
/// stable across renders.
pub(crate) fn layout_positions(
    locations: &[(LocationId, CardCode)],
) -> BTreeMap<LocationId, (u16, u16)> {
    // All authored cells are reserved up front so a fallback never lands on one.
    let mut taken: BTreeSet<(u16, u16)> = locations
        .iter()
        .filter_map(|(_, code)| location_grid_pos(code))
        .collect();
    let mut cursor: (u16, u16) = (0, 0);
    let mut out = BTreeMap::new();
    for (id, code) in locations {
        let pos = location_grid_pos(code).unwrap_or_else(|| {
            while taken.contains(&cursor) {
                cursor = advance_cell(cursor);
            }
            let p = cursor;
            taken.insert(p);
            cursor = advance_cell(cursor);
            p
        });
        out.insert(*id, pos);
    }
    // Normalize: shift so the placed nodes start at (0, 0), dropping any leading
    // empty columns/rows a departed location leaves behind (e.g. the Study's
    // column once Act 1 removes it). Interior gaps are not collapsed (no
    // Core/Dunwich layout has them).
    let min_col = out.values().map(|(c, _)| *c).min().unwrap_or(0);
    let min_row = out.values().map(|(_, r)| *r).min().unwrap_or(0);
    for (col, row) in out.values_mut() {
        *col -= min_col;
        *row -= min_row;
    }
    out
}

/// Row-major next cell, wrapping after [`FALLBACK_COLS`] columns.
fn advance_cell((col, row): (u16, u16)) -> (u16, u16) {
    if col + 1 >= FALLBACK_COLS {
        (0, row + 1)
    } else {
        (col + 1, row)
    }
}

/// The grid's size in cells, `(columns, rows)`, spanning every placed node.
fn grid_size(positions: &BTreeMap<LocationId, (u16, u16)>) -> (u16, u16) {
    let cols = positions.values().map(|(c, _)| *c).max().unwrap_or(0) + 1;
    let rows = positions.values().map(|(_, r)| *r).max().unwrap_or(0) + 1;
    (cols, rows)
}

/// The centre of cell `(col, row)` in a `(cols, rows)` grid, as percentages of
/// the map's width and height.
///
/// The map fills its box, and each cell takes an equal share of it, so a
/// taller or wider box spreads the nodes rather than leaving dead space. A
/// node's *card* sits centred on its cell's centre (`style.css` shifts the
/// node left by half the card and the token rail, and the line layer with it),
/// so this is also where the connection lines anchor: the middle of the card,
/// not of the node, whose own centre falls between card and rail. Below the
/// map's minimum size the box pans instead.
fn cell_centre((col, row): (u16, u16), (cols, rows): (u16, u16)) -> (f32, f32) {
    let pct = |i: u16, n: u16| (f32::from(i) + 0.5) * 100.0 / f32::from(n);
    (pct(col, cols), pct(row, rows))
}

/// One numeral in a location's text header, the fallback a node shows when its
/// card image fails: the class that gives it its shape and colour, the numeral
/// itself, and the words only its name and its popover carry.
///
/// The header is `[shroud] Name [clues]`, so each quantity is read by its
/// position and its colour; the words "shroud" and "clues" are gone from the
/// face of the card.
struct HeaderBadge {
    class: &'static str,
    text: String,
    words: String,
}

impl HeaderBadge {
    /// The placeholder both slots show on an **unrevealed** location, which has
    /// neither value to print. RR glossary, "Location Cards": a location enters
    /// play unrevealed "so that the side with no shroud value and/or clue value
    /// is faceup". The engine's `Location` carries the fields regardless, so a
    /// header that just read them would print the revealed side's numbers on a
    /// face-down card.
    fn unknown(quantity: &str) -> Self {
        Self {
            class: "badge badge--unknown",
            text: "?".to_string(),
            words: format!("unrevealed: no {quantity} value"),
        }
    }

    fn shroud(loc: &Location) -> Self {
        if !loc.revealed {
            return Self::unknown("shroud");
        }
        Self {
            class: "badge badge--shroud",
            text: loc.shroud.to_string(),
            words: format!("shroud {}", loc.shroud),
        }
    }

    /// `None` for no clues: zero clues have no badge, on the card image's
    /// corner and in this header alike, and the header keeps the slot empty.
    fn clues(loc: &Location) -> Option<Self> {
        if !loc.revealed {
            return Some(Self::unknown("clue"));
        }
        (loc.clues > 0).then(|| Self {
            class: "badge badge--clues",
            text: loc.clues.to_string(),
            words: format!("clues {}", loc.clues),
        })
    }

    /// The badge, and the popover of its words, which opens in place of the one
    /// of the `node` it is in. The popover goes in the node rather than in the
    /// badge, whose `clip-path` would cut it away.
    fn into_views(self, node: Hover) -> (impl IntoView, impl IntoView) {
        let Self { class, text, words } = self;
        let hover = Hover::new();
        let handlers = hover_inside(hover, node);
        (
            view! {
                <span class=class role="img" aria-label=words.clone() {..handlers}>{text}</span>
            },
            view! { <TextPopover hover=hover text=words/> },
        )
    }
}

/// The badge on a location's card image: its clues, on a revealed location
/// that has any. The shroud is printed on the image itself, and an unrevealed
/// location shows the side with no clue value (RR glossary, "Location Cards"),
/// so the clues it holds stay off it.
fn location_badge(loc: &Location) -> Option<Badge> {
    loc.revealed
        .then(|| Badge::new(BadgeKind::Clues, loc.clues))
        .flatten()
}

/// A location's card image: the back side while it is unrevealed, the front
/// once it is revealed. A single-sided location's back-side request fails into
/// the fallback.
fn location_image(loc: &Location) -> CardImage {
    if loc.revealed {
        CardImage::front(&loc.code)
    } else {
        CardImage::back_or_front(&loc.code)
    }
}

/// One `<line>` per undirected pair of connected, in-play locations, between
/// card centres ([`cell_centre`]). A peer not in `positions` (set-aside, not yet
/// in play) is skipped. Dedups by ordered `LocationId` pair so each edge draws
/// once.
fn connection_lines(
    game: &GameState,
    positions: &BTreeMap<LocationId, (u16, u16)>,
) -> Vec<impl IntoView> {
    let grid = grid_size(positions);
    let mut seen: BTreeSet<(u32, u32)> = BTreeSet::new();
    let mut lines = Vec::new();
    for loc in game.locations.values() {
        let Some(&a) = positions.get(&loc.id) else {
            continue;
        };
        for peer in &loc.connections {
            let Some(&b) = positions.get(peer) else {
                continue; // peer not in play
            };
            let key = (loc.id.0.min(peer.0), loc.id.0.max(peer.0));
            if !seen.insert(key) {
                continue;
            }
            let (x1, y1) = cell_centre(a, grid);
            let (x2, y2) = cell_centre(b, grid);
            lines.push(view! {
                <line
                    class="map-line"
                    x1=format!("{x1}%")
                    y1=format!("{y1}%")
                    x2=format!("{x2}%")
                    y2=format!("{y2}%")
                />
            });
        }
    }
    lines
}

/// One occupant's marker in a location's rail, and the popover hovering it
/// opens: an **art crop** of `code`'s card image (`card_image::Frame::Marker`)
/// with `badges` on its corners, falling back to `token`, the text token,
/// when the image fails; and the whole card image, which falls back to the
/// whole `Card` (`in_play`'s live state on it, for a card in play), over `note`.
fn marker_with_popover(
    code: &CardCode,
    in_play: Option<CardInPlay>,
    badges: impl IntoIterator<Item = Badge>,
    token: impl IntoView + 'static,
    note: Option<String>,
    hover: Hover,
) -> impl IntoView {
    let code = code.clone();
    card::image_with_popover(code, Frame::Marker, badges, token, in_play, note, hover)
}

/// The pointer handlers of something hosting `hover` (a rail occupant, a header
/// badge) inside the node hosting `node`: its popover opens in place of the
/// node's, never beside it ([`Hover::closed_over`]).
fn hover_inside(hover: Hover, node: Hover) -> impl Attribute {
    (hover.handlers(), node.closed_over())
}

/// One rail marker for a [`CardInPlay`] sitting at a location — an uncontrolled
/// card in `cards_at_location` or one of the location's `attachments`. Unlike
/// the investigator and enemy markers beside it this one is *interactive*: the
/// engine anchors an ability granted to such a card to the card's own instance
/// (`AbilitySource::InPlay(instance)` → `OptionTarget::CardInstance(instance)`),
/// and while nothing on the board carried that anchor the Parlor's granted
/// Parley on Lita Chantler 01117 was unreachable — the deadlock ADR 0011 names,
/// *"an option the engine anchors to a surface the client does not render is
/// unreachable rather than merely misplaced"*. Mirrors
/// [`InPlayCardView`](crate::card::InPlayCardView), the play-area surface with
/// the same anchor.
///
/// `class` is the host's hue class and `note` the parenthetical its text token
/// gives to say which zone it is in.
fn card_token(
    cards: &CardRegistry,
    card: &CardInPlay,
    class: &'static str,
    note: &'static str,
    pending: &[ChoiceOption],
    node_hover: Hover,
) -> impl IntoView {
    let name = names::card_name(cards, &card.code);
    let exhausted = card.exhausted;
    let menu_opts =
        interaction::options_for(pending, &OptionTarget::CardInstance(card.instance_id));
    let actionable = !menu_opts.is_empty();
    let open = RwSignal::new(None::<(i32, i32)>);
    let hover = Hover::beside_menu(open);
    let token = view! {
        {name} {note}
        {exhausted.then(|| view! { <span>" (exhausted)"</span> })}
    };
    let badges = in_play_badges(card, HarmAmount::default());
    view! {
        <div
            class=format!("rail-marker {class}")
            class:actionable=actionable
            class:rail-marker--exhausted={exhausted}
            {..hover_inside(hover, node_hover)}
        >
            {marker_with_popover(&card.code, Some(card.clone()), badges, token, None, hover)}
            {
                // wasm-only: the trigger + menu read/submit via web_sys / the
                // wasm-only OutboundTx. On host the block is empty; `menu_opts`
                // is still used above by `actionable`, so no unused-var warning.
                #[cfg(target_arch = "wasm32")]
                actionable.then(|| interaction::menu_layer(menu_opts, open))
            }
        </div>
    }
}

/// A location's popover in text: its name and, on a revealed location, the
/// printed text its header leaves out (traits, ability text, victory). An
/// unrevealed location says so and withholds the rest, which is hidden
/// information; the caller passes no `meta` for it. It is the fallback of the
/// card image the popover shows.
fn location_popover(
    name: &str,
    revealed: bool,
    meta: Option<&'static CardMetadata>,
) -> impl IntoView {
    let traits = meta
        .filter(|m| !m.traits.is_empty())
        .map(|m| format!("{}.", m.traits.join(". ")));
    let text = meta
        .and_then(|m| m.text.as_deref())
        .map(|t| card::render_segments(card::parse_card_text(t)));
    let victory = meta.and_then(|m| match &m.kind {
        CardKind::Location { victory, .. } => *victory,
        _ => None,
    });
    view! {
        <div class="popover-title">
            {name.to_owned()}
            {victory.map(|n| {
                view! {
                    <span class="victory-pip" title=format!("victory {n}")>
                        {format!("\u{2605}{n}")}
                    </span>
                }
            })}
        </div>
        {(!revealed).then(|| view! { <div class="card-traits">"Unrevealed"</div> })}
        {traits.map(|t| view! { <div class="card-traits">{t}</div> })}
        {text.map(|t| view! { <div class="card-text">{t}</div> })}
    }
}

/// The enemies at `loc` engaged with nobody: the ones its rail draws. An
/// engaged enemy is drawn in its investigator's panel instead.
fn unengaged_enemies<'a>(game: &'a GameState, loc: &Location) -> impl Iterator<Item = &'a Enemy> {
    let at = loc.id;
    game.enemies
        .iter()
        .filter(move |(&id, e)| e.current_location == Some(at) && !game.is_engaged(id))
        .map(|(_, e)| e)
}

/// Whether any option is anchored to a marker in `loc`'s rail — a card at the
/// location, an attachment, or an unengaged enemy — the predicate the node's
/// `has-menu` lift reads. Pure.
fn rail_has_options(game: &GameState, loc: &Location, pending: &[ChoiceOption]) -> bool {
    let cards = loc
        .cards_at_location
        .iter()
        .chain(loc.attachments.iter())
        .map(|c| OptionTarget::CardInstance(c.instance_id));
    let enemies = unengaged_enemies(game, loc).map(|e| OptionTarget::Enemy(e.id));
    cards
        .chain(enemies)
        .any(|anchor| !interaction::options_for(pending, &anchor).is_empty())
}

/// The map panel: one absolutely-positioned container node per in-play
/// location, holding the investigators and unengaged enemies in it.
///
/// Connection lines are drawn by a private helper; SVG lines sit behind the
/// nodes. Read-only — pure derivation of `game`.
#[expect(
    clippy::too_many_lines,
    reason = "derives every node's occupants and option anchors inline, one `view!` per \
              location"
)]
pub fn location_map(game: &GameState) -> impl IntoView {
    let locs: Vec<_> = game
        .locations
        .values()
        .map(|l| (l.id, l.code.clone()))
        .collect();
    let positions = layout_positions(&locs);
    let grid = grid_size(&positions);
    let cards = registry::use_cards();

    // The live prompt's options, for glow + per-node context menus.
    // Absent (native / no prompt) → empty → no node is actionable.
    let pending = interaction::pending_options_untracked();
    let open_tab_signal = use_context::<OpenTabSignal>();

    let nodes: Vec<_> = game
        .locations
        .values()
        .map(|loc| {
            let (x, y) = cell_centre(positions[&loc.id], grid);
            // The node's hover, which the rail's markers close while the
            // pointer is over one of them. The pointer enters the *node*, not
            // the card: when the location is actionable its `.menu-hit` lies
            // over the card and takes the events. The popover closes while the
            // node's menu is open.
            let open = RwSignal::new(None::<(i32, i32)>);
            let hover = Hover::beside_menu(open);
            let invs: Vec<_> = game
                .investigators
                .values()
                .filter(|i| i.current_location == Some(loc.id))
                .map(|i| {
                    // Name only: in a row this short, three tokens of stats
                    // would push the node into the row below. The stats are
                    // the investigator's panel's, and the popover's.
                    let stats = format!(
                        "{}/{} hp · {}/{} san · clues {}",
                        i.damage(),
                        i.max_health(cards),
                        i.horror(),
                        i.max_sanity(cards),
                        i.clues
                    );
                    // A click opens their tab. Mounted without the board's
                    // contexts, the marker opens nothing.
                    let investigator = i.id;
                    let token = view! { <span class="token-name">{i.name.clone()}</span> };
                    let marker_hover = Hover::new();
                    let note = Some(stats.clone());
                    view! {
                        <div
                            class="rail-marker inv-token"
                            role="group"
                            aria-label=stats
                            on:click=move |_| {
                                if let Some(signal) = open_tab_signal {
                                    signal.click(investigator);
                                }
                            }
                            {..hover_inside(marker_hover, hover)}
                        >
                            {marker_with_popover(
                                &i.investigator_card.code,
                                None,
                                None,
                                token,
                                note,
                                marker_hover,
                            )}
                        </div>
                    }
                })
                .collect();
            let enemies: Vec<_> = unengaged_enemies(game, loc)
                .map(|e| {
                    // Its damage is a badge on the marker, its exhaustion a
                    // turn of the marker; the text token says both in words.
                    let token = view! {
                        {e.name.clone()} " health " {e.damage} "/" {e.max_health}
                        {e.exhausted.then(|| view! { <span>" (exhausted)"</span> })}
                    };
                    let badge = Badge::new(BadgeKind::Damage, e.damage);
                    // The marker is the only surface drawing an unengaged
                    // enemy, so the options anchored to it (Fight and Engage
                    // on an evaded one) open here, as a rail card's do.
                    let menu_opts = interaction::options_for(&pending, &OptionTarget::Enemy(e.id));
                    let actionable = !menu_opts.is_empty();
                    let open = RwSignal::new(None::<(i32, i32)>);
                    let marker_hover = Hover::beside_menu(open);
                    view! {
                        <div
                            class="rail-marker enemy-token"
                            class:actionable=actionable
                            class:rail-marker--exhausted={e.exhausted}
                            {..hover_inside(marker_hover, hover)}
                        >
                            {marker_with_popover(&e.code, None, badge, token, None, marker_hover)}
                            {
                                // wasm-only, as on `card_token`.
                                #[cfg(target_arch = "wasm32")]
                                actionable.then(|| interaction::menu_layer(menu_opts, open))
                            }
                        </div>
                    }
                })
                .collect();
            // Cards put into play *at* the location, under nobody's control
            // (Lita Chantler 01117 in the Parlor). They are in play — RR
            // "In Play and Out of Play" counts a card "at a location" as such —
            // so the node has to show them; nobody's play area will.
            let at_location: Vec<_> = loc
                .cards_at_location
                .iter()
                .map(|c| {
                    card_token(
                        cards,
                        c,
                        "at-location-token",
                        " (uncontrolled)",
                        &pending,
                        hover,
                    )
                })
                .collect();
            // The location's own attachments (Obscuring Fog 01168). Same zone
            // shape, same reason the node has to show them.
            let attachments: Vec<_> = loc
                .attachments
                .iter()
                .map(|c| card_token(cards, c, "attachment-token", " (attached)", &pending, hover))
                .collect();
            let style = format!("--x:{x}%;--y:{y}%;");
            // How many markers the rail holds: a crowded rail shrinks them
            // to stand beside the card (`style.css`, `.node-tokens`).
            let rail_n = invs.len() + enemies.len() + at_location.len() + attachments.len();
            let rail_style = format!("--rail-n:{rail_n};");
            let menu_opts = interaction::options_for(&pending, &OptionTarget::Location(loc.id));
            let actionable = !menu_opts.is_empty();
            let base = if loc.revealed {
                "map-location"
            } else {
                "map-location unrevealed"
            };
            // `actionable` is the node's *card* — its own options. The lift out
            // of the map's `z-index: 1` band is a separate class, because a rail
            // token can be the only actionable surface in the node, and its menu
            // renders inside whichever band the node sits in.
            let node_class = if actionable {
                format!("{base} actionable has-menu")
            } else if rail_has_options(game, loc, &pending) {
                format!("{base} has-menu")
            } else {
                base.to_string()
            };
            // Corpus metadata (traits / ability text / victory) only for a
            // revealed location — the unrevealed side is hidden information —
            // and only when the registry knows the code (a synthetic registry
            // or an unknown code yields none).
            let meta = loc
                .revealed
                .then(|| cards.metadata_for(&loc.code))
                .flatten();
            let popover_name = loc.name.clone();
            let revealed = loc.revealed;
            let image = location_image(loc);
            let badge = location_badge(loc);
            // The fallback is the text card: a header of shroud, name and
            // clues, the three things a player acts on every turn.
            let (shroud, shroud_popover) = HeaderBadge::shroud(loc).into_views(hover);
            let (clues, clues_popover) = HeaderBadge::clues(loc)
                .map(|badge| badge.into_views(hover))
                .unzip();
            let header = view! {
                <div class="loc-card">
                    <div class="loc-head">
                        {shroud}
                        // The name wraps in the narrow card, and carries
                        // its full text as a title too.
                        <span class="loc-name" title=loc.name.clone()>{loc.name.clone()}</span>
                        {match clues {
                            Some(clues) => clues.into_any(),
                            None => view! { <span class="badge-slot"></span> }.into_any(),
                        }}
                    </div>
                </div>
            };
            let card = image.view_with_badges(Frame::Slot, badge.clone(), None, header);
            view! {
                <div
                    class=node_class
                    data-loc=loc.name.clone()
                    style={style}
                    {..hover.handlers()}
                >
                    // The location's card image, the side in effect showing:
                    // its shroud is printed on it, its clues a badge.
                    {card}
                    <Popover hover=hover>
                        {image.view_with_badges(
                            Frame::Hover,
                            badge.clone(),
                            None,
                            location_popover(&popover_name, revealed, meta),
                        )}
                    </Popover>
                    {shroud_popover}
                    {clues_popover}
                    // The satellite rail: one square art-crop marker per
                    // occupant, laid out beside the card rather than inside
                    // it, so a long printed text can never push one out of
                    // view.
                    <div class="node-tokens" style=rail_style>
                        {invs}
                        {enemies}
                        {at_location}
                        {attachments}
                    </div>
                    {
                        // wasm-only: the menu trigger + menu read/submit via web_sys /
                        // the wasm-only OutboundTx. On host the block is empty; `menu_opts`
                        // is still used above by `actionable`, so no unused-var warning.
                        #[cfg(target_arch = "wasm32")]
                        actionable.then(|| interaction::menu_layer(menu_opts, open))
                    }
                </div>
            }
        })
        .collect();

    let lines = connection_lines(game, &positions);
    let (cols, rows) = grid;
    view! {
        <section class="map" style=format!("--cols:{cols};--rows:{rows};")>
            <svg class="map-lines">{lines}</svg>
            {nodes}
        </section>
    }
}

#[cfg(test)]
mod tests {
    use game_core::engine::OptionId;
    use game_core::state::{
        CardInstanceId, EnemyId, GameStateBuilder, InvestigatorId, Owner as CardOwner,
    };
    use game_core::test_support::{enemy, location, seat, BoardLookup as _, TEST_REGISTRIES};

    use super::*;

    #[test]
    fn known_gathering_codes_have_authored_cells() {
        assert_eq!(location_grid_pos(&"01112".into()), Some((2, 1)));
        assert_eq!(location_grid_pos(&"01113".into()), Some((2, 0)));
        assert_eq!(location_grid_pos(&"01111".into()), Some((0, 1)));
        assert_eq!(location_grid_pos(&"01114".into()), Some((3, 1))); // Cellar
        assert_eq!(location_grid_pos(&"01115".into()), Some((2, 2))); // Parlor
    }

    #[test]
    fn unknown_code_has_no_authored_cell() {
        assert_eq!(location_grid_pos(&"99999".into()), None);
    }

    #[test]
    fn authored_code_uses_its_cell_unknown_gets_a_free_one() {
        let locs = vec![
            (LocationId(1), CardCode::new("01112")), // authored (2, 1)
            (LocationId(2), CardCode::new("99999")), // fallback
        ];
        let pos = layout_positions(&locs);
        assert_eq!(pos[&LocationId(1)], (2, 1));
        // The fallback location gets *some* cell, and it must not collide with
        // the authored cell.
        assert_ne!(pos[&LocationId(2)], (2, 1));
    }

    #[test]
    fn two_unknown_codes_get_distinct_cells() {
        let locs = vec![
            (LocationId(1), CardCode::new("aaaaa")),
            (LocationId(2), CardCode::new("bbbbb")),
        ];
        let pos = layout_positions(&locs);
        assert_ne!(pos[&LocationId(1)], pos[&LocationId(2)]);
    }

    #[test]
    fn positions_are_normalized_to_origin() {
        // Post-Study Gathering set — all authored at cols 2-3 (Study's col 0/1
        // is gone). Hallway 01112 (2,1), Attic 01113 (2,0), Cellar 01114 (3,1),
        // Parlor 01115 (2,2).
        let locs = vec![
            (LocationId(1), CardCode::new("01112")),
            (LocationId(2), CardCode::new("01113")),
            (LocationId(3), CardCode::new("01114")),
            (LocationId(4), CardCode::new("01115")),
        ];
        let pos = layout_positions(&locs);
        let min_col = pos.values().map(|(c, _)| *c).min().unwrap();
        let min_row = pos.values().map(|(_, r)| *r).min().unwrap();
        assert_eq!(min_col, 0, "leading empty column not removed: {pos:?}");
        assert_eq!(min_row, 0, "leading empty row not removed: {pos:?}");
        // Relative offset preserved: Cellar one column right of Hallway.
        assert_eq!(
            pos[&LocationId(3)].0,
            pos[&LocationId(1)].0 + 1,
            "relative column offset not preserved: {pos:?}"
        );
    }

    /// The Parlor's granted Parley is anchored to Lita's instance, so the node
    /// holding her has to lift its band even though its own card is inert.
    #[test]
    fn a_rail_card_anchored_option_is_seen_by_the_node() {
        let lita = CardInstanceId(60);
        let game =
            GameStateBuilder::new()
                .with_location(location(5).name("Parlor").cards_at_location([
                    CardInPlay::enter_play(CardCode::new("01117"), lita, CardOwner::Scenario),
                ]))
                .build();
        let parlor = &game.locations[&LocationId(5)];
        let anchored =
            vec![ChoiceOption::new(OptionId(0), "Parley").at(OptionTarget::CardInstance(lita))];
        assert!(rail_has_options(&game, parlor, &anchored));
        // An option anchored to the location itself is the node's own, not the
        // rail's, and an option anchored to a different instance is nobody's.
        let elsewhere = vec![
            ChoiceOption::new(OptionId(0), "Investigate").at(OptionTarget::Location(parlor.id)),
            ChoiceOption::new(OptionId(1), "Activate")
                .at(OptionTarget::CardInstance(CardInstanceId(61))),
        ];
        assert!(!rail_has_options(&game, parlor, &elsewhere));
    }

    /// An evaded Ghoul sits unengaged on the Study's rail, and the engine
    /// anchors Fight and Engage to it, so the node lifts for its marker's
    /// menu. Once engaged it is drawn in the investigator's panel, not the
    /// rail, so the same option no longer lifts the node; nor does an option
    /// on an enemy somewhere else.
    #[test]
    fn an_unengaged_enemy_anchored_option_is_seen_by_the_node() {
        const STUDY: LocationId = LocationId(1);
        const HALLWAY: LocationId = LocationId(2);
        const GHOUL: EnemyId = EnemyId(100);
        let study = || location(STUDY).name("Study");
        let fight = vec![ChoiceOption::new(OptionId(0), "Fight").at(OptionTarget::Enemy(GHOUL))];

        let evaded = GameStateBuilder::new()
            .with_location(study())
            .with_location(location(HALLWAY).name("Hallway"))
            .with_enemy(enemy(GHOUL).at(STUDY).exhausted())
            .build();
        assert!(rail_has_options(&evaded, evaded.location(STUDY), &fight));
        assert!(!rail_has_options(&evaded, evaded.location(HALLWAY), &fight));

        let engaged = GameStateBuilder::new()
            .with_location(study())
            .with_seat(seat(1).at(STUDY))
            .with_enemy(enemy(GHOUL).engaged_with(InvestigatorId(1)))
            .build();
        assert!(!rail_has_options(&engaged, engaged.location(STUDY), &fight));
    }

    /// A revealed location's clues are a badge on its card image; none is a
    /// zero count, and an unrevealed location, whose printed side has no clue
    /// value, shows none whatever it holds.
    #[test]
    fn only_a_revealed_locations_clues_are_a_badge() {
        let shown = |loc: &Location| -> Option<(BadgeKind, u8)> {
            location_badge(loc).map(|b| (b.kind(), b.value()))
        };
        let study = location(1).clues(2).mint(TEST_REGISTRIES);
        assert_eq!(shown(&study), Some((BadgeKind::Clues, 2)));
        let empty = location(2).clues(0).mint(TEST_REGISTRIES);
        assert_eq!(shown(&empty), None);
        let hidden = location(3).clues(2).unrevealed().mint(TEST_REGISTRIES);
        assert_eq!(shown(&hidden), None);
    }

    /// An attachment is the same rail, so it is read the same way.
    #[test]
    fn an_attachment_anchored_option_is_seen_too() {
        let fog = CardInstanceId(61);
        let game = GameStateBuilder::new()
            .with_location(
                location(5)
                    .name("Parlor")
                    .attachments([CardInPlay::enter_play(
                        CardCode::new("01168"),
                        fog,
                        CardOwner::EncounterDeck,
                    )]),
            )
            .build();
        let parlor = &game.locations[&LocationId(5)];
        let anchored =
            vec![ChoiceOption::new(OptionId(0), "Discard").at(OptionTarget::CardInstance(fog))];
        assert!(rail_has_options(&game, parlor, &anchored));
        assert!(!rail_has_options(&game, parlor, &[]));
    }
}
