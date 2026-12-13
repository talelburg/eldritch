//! The dock's investigator block: the investigator's card image, landscape,
//! the skill band beneath it, and the stat ledger beside it.
//!
//! The image base is the tests' stub, a blank image that always loads: these
//! tests assert `src` and `alt`, and fire `error` themselves to drive the
//! fallback.
//! Roland Banks 01001 is a real corpus card: 9 health, 5 sanity, and willpower
//! 3, intellect 3, combat 4, agility 2, as `core.json` prints them.
#![cfg(target_arch = "wasm32")]

use game_core::engine::modified_value::{Contribution, ContributionSource, ModifierBreakdown};
use game_core::engine::EngineOutcome;
use game_core::state::{CardCode, GameStateBuilder, InvestigatorId, LocationId};
use game_core::test_support::{location, seat, AnyKind, Seat};
use leptos::prelude::*;
use leptos::task;
use wasm_bindgen_test::*;
use web::assigned_harm::CardDeal;
use web::investigator_block::InvestigatorCardView;
use web::registry::provide_cards;
use web_sys::{Element, HtmlElement};

use crate::common;

/// Roland Banks.
const ROLAND: &str = "01001";
/// Daisy Walker: *"You may take an additional action during your turn, which
/// can only be used on \[\[Tome\]\] \[action\] abilities."*
const DAISY: &str = "01002";
/// Beat Cop: *"You get +1 \[combat\]."*
const BEAT_COP: &str = "01018";
/// Leo De Luca: *"You may take an additional action during your turn."*
const LEO: &str = "01048";

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

/// The name an unrestricted additional action's pip carries.
const ADDITIONAL: &str = "Additional action: used before your standard actions";
/// The name the pip of Daisy's additional action carries.
const TOME_ONLY: &str = "Additional action: only for action abilities on Tome cards";

/// Roland with 2 damage, 1 horror, 4 resources, 3 clues and 2 actions left,
/// and Roland's .38 Special 01006 in hand, so the hand row takes its height;
/// the dock's investigator block.
async fn rolands_block() -> Element {
    rolands_block_with_harm(2, 1).await
}

/// [`rolands_block`], with `damage` and `horror` on Roland instead.
async fn rolands_block_with_harm(damage: u8, horror: u8) -> Element {
    common::inject_style();
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .as_card(ROLAND)
                .harm(damage, horror)
                .resources(4)
                .clues(3)
                .actions(2)
                .hand(["01006"]),
        )
        .build();
    let root = common::mount_board(
        common::hello(state, EngineOutcome::Done),
        &cards::TEST_REGISTRY,
    )
    .await
    .root;
    common::one(&root, ".dock .investigator-block")
}

#[wasm_bindgen_test]
async fn the_investigator_shows_their_card_image_landscape() {
    let block = rolands_block().await;
    let img = common::one(&block, ".investigator-card img");

    common::assert_card_image(&img, "01001.png", "Roland Banks");
    assert_eq!(
        common::computed(&img, "aspect-ratio"),
        "418 / 300",
        "an investigator's front is printed landscape"
    );
}

#[wasm_bindgen_test]
async fn hovering_the_investigator_shows_their_card_image_at_native_size() {
    let block = rolands_block().await;
    let slot = common::one(&block, ".investigator-card .card-slot");

    common::hover(&slot).await;
    let img = common::one(&common::one(&slot, ".popover"), "img");
    common::assert_card_image(&img, "01001.png", "Roland Banks");
    assert_eq!(
        common::computed(&img, "width"),
        "418px",
        "ArkhamDB's landscape 418 px"
    );
    common::unhover(&slot).await;
}

#[wasm_bindgen_test]
async fn an_investigator_whose_image_fails_shows_their_tile_and_hovers_their_card() {
    let block = rolands_block().await;
    let slot = common::one(&block, ".investigator-card .card-slot");

    common::fail_image(&common::one(&slot, "img")).await;
    let tile = common::one(&slot, ".tile");
    assert!(common::shown(&tile), "the tile stands in for the image");
    assert_eq!(common::text_of(&tile, ".tile-name"), "Roland Banks");
    let harm = common::names(&["dmg 2/9", "hor 1/5"]);
    assert_eq!(common::texts_in(&tile, ".chip--live"), harm);
    assert!(
        !common::shown(&common::one(&slot, ".corner-badge--damage")),
        "the tile gives the damage, not a badge"
    );

    common::hover(&slot).await;
    let card = common::one(&common::one(&slot, ".popover"), ".card");
    assert!(
        common::shown(&card),
        "the whole card stands in for the image"
    );
    assert_eq!(common::text_of(&card, ".card-name"), "Roland Banks");
    assert_eq!(common::texts_in(&card, ".chip--live"), harm);
    common::unhover(&slot).await;
}

/// Check that `image`, a card image of Roland's, shows 2 damage in its
/// bottom-left corner and 1 horror in its bottom-right, each named for how
/// much of the printed 9 health or 5 sanity it is.
fn assert_shows_rolands_harm(image: &Element) {
    let card = common::rect(image, "img");
    let damage = common::one(image, ".corner-badge--damage");
    let horror = common::one(image, ".corner-badge--horror");
    for (badge, count, name) in [
        (&damage, "2", "2 damage out of 9 maximum health"),
        (&horror, "1", "1 horror out of 5 maximum sanity"),
    ] {
        assert_eq!(badge.text_content().as_deref(), Some(count));
        common::assert_named(badge, name);
        let bottom = badge.get_bounding_client_rect().bottom();
        assert!(
            (0.0..10.0).contains(&(card.bottom() - bottom)),
            "{name}: the badge ends at {bottom}, the card at {}",
            card.bottom()
        );
    }
    let (damage, horror) = (
        damage.get_bounding_client_rect(),
        horror.get_bounding_client_rect(),
    );
    assert!(
        (0.0..10.0).contains(&(damage.left() - card.left())),
        "damage in the left corner: {} of {}",
        damage.left(),
        card.left()
    );
    assert!(
        (0.0..10.0).contains(&(card.right() - horror.right())),
        "horror in the right corner: {} of {}",
        horror.right(),
        card.right()
    );
}

#[wasm_bindgen_test]
async fn the_investigators_damage_and_horror_are_badges_on_both_their_images() {
    let block = rolands_block().await;
    let slot = common::one(&block, ".investigator-card .card-slot");
    assert_shows_rolands_harm(&common::one(&slot, ".card-image--slot"));

    common::hover(&slot).await;
    assert_shows_rolands_harm(&common::one(&slot, ".popover .card-image--hover"));
    common::unhover(&slot).await;
}

#[wasm_bindgen_test]
async fn an_investigator_has_no_badge_for_zero_damage_or_zero_horror() {
    for (damage, horror, kinds) in [(0, 0, vec![]), (0, 1, vec!["1"]), (3, 0, vec!["3"])] {
        let block = rolands_block_with_harm(damage, horror).await;
        assert_eq!(
            common::texts_in(&block, ".investigator-card .corner-badge"),
            common::names(&kinds),
            "{damage} damage, {horror} horror"
        );
    }
}

#[wasm_bindgen_test]
async fn the_pointer_reaches_the_investigators_damage_and_horror_badges() {
    let block = rolands_block().await;
    let slot = common::one(&block, ".investigator-card .card-slot");
    for kind in ["damage", "horror"] {
        let badge = common::one(&slot, &format!(".corner-badge--{kind}"));
        common::assert_badge_takes_the_pointer(&slot, &badge).await;
    }
}

/// No printed card changes a maximum, so Roland's is made up.
#[wasm_bindgen_test]
async fn a_changed_maximum_is_explained_in_rows_under_the_damage() {
    let game = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card(ROLAND).harm(2, 0))
        .build();
    let instance = game.investigators[&INV].investigator_card.clone();
    let maximum = |base, contributions| ModifierBreakdown {
        base,
        substitution: None,
        contributions,
    };
    let beat_cop = Contribution {
        source: ContributionSource::Card {
            code: CardCode::new(BEAT_COP),
            instance: None,
        },
        delta: 1,
    };
    let (_, root) = common::mount(move || {
        provide_cards(&cards::TEST_REGISTRY);
        common::provide_stub_images();
        view! {
            <InvestigatorCardView
                instance=instance
                max_health=maximum(9, vec![beat_cop])
                max_sanity=maximum(5, vec![])
                deal=CardDeal::default()
            />
        }
    });
    task::tick().await;

    common::hover(&common::one(&root, ".corner-badge--damage")).await;
    let popover = common::one(&root, ".popover");
    assert_eq!(
        common::text_of(&popover, ".popover-text"),
        "2 damage out of 10 maximum health"
    );
    assert_eq!(
        common::texts_in(&popover, ".composition-row"),
        ["Printed9", "Beat Cop+1"]
    );
    assert!(common::absent(&popover, ".popover-title"), "no heading");
}

#[wasm_bindgen_test]
async fn the_ledger_beside_the_card_reads_each_stat_by_name() {
    let block = rolands_block().await;
    let ledger = common::one(&block, ".inv-ledger");

    assert_eq!(
        common::texts_in(&ledger, ".inv-stat dt"),
        common::names(&["Resources", "Clues", "Actions", "Status"])
    );
    assert!(
        common::text_of(&ledger, ".inv-resources dd").starts_with('4'),
        "four resources, then the Gain resource control"
    );
    assert_eq!(
        common::count(&ledger, ".inv-resources .resource-control"),
        1
    );
    assert_eq!(common::text_of(&ledger, ".inv-clues dd"), "3");
    assert_eq!(common::count(&ledger, ".inv-actions dd .pip"), 2);
    assert_eq!(common::text_of(&ledger, ".inv-status dd"), "Active");
}

/// The action pips in the ledger of `investigator`, on their open turn.
async fn pips_on_turn(investigator: impl Into<Seat<AnyKind>>) -> Vec<Element> {
    common::inject_style();
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(investigator)
        .open_turn(INV)
        .build();
    let root = common::mount_board(
        common::hello(state, EngineOutcome::Done),
        &cards::TEST_REGISTRY,
    )
    .await
    .root;
    common::all(&root, ".dock .inv-ledger .inv-actions .pip")
}

/// What the popover each pip opens reads, in order, `None` for a pip that opens
/// none. A popover reads as its pip is named.
async fn hovers(pips: &[Element]) -> Vec<Option<String>> {
    let mut read = Vec::new();
    for pip in pips {
        let ledger = pip.closest(".inv-ledger").expect("closest").expect("one");
        common::hover(pip).await;
        let text = common::popover_text(&ledger);
        common::assert_named(pip, text.as_deref().unwrap_or("Standard action"));
        common::unhover(pip).await;
        assert!(common::absent(&ledger, ".popover"), "closed again");
        read.push(text);
    }
    read
}

#[wasm_bindgen_test]
async fn daisys_ledger_shows_three_standard_pips_then_the_tome_one() {
    let pips = pips_on_turn(seat(1).as_card(DAISY).at(HERE)).await;
    assert_eq!(
        hovers(&pips).await,
        [None, None, None, Some(TOME_ONLY.into())]
    );
}

#[wasm_bindgen_test]
async fn with_leo_in_play_a_ledger_shows_an_unrestricted_additional_pip() {
    let pips = pips_on_turn(seat(1).as_card(ROLAND).at(HERE).in_play([LEO])).await;
    assert_eq!(
        hovers(&pips).await,
        [None, None, None, Some(ADDITIONAL.into())]
    );
}

/// Standard, then unrestricted additional, then restricted: gold, cyan, and
/// cyan with a hole, all one size.
#[wasm_bindgen_test]
async fn the_three_kinds_of_pip_stand_in_order_and_look_different_at_one_size() {
    let pips = pips_on_turn(seat(1).as_card(DAISY).at(HERE).in_play([LEO])).await;
    assert_eq!(
        hovers(&pips).await,
        [
            None,
            None,
            None,
            Some(ADDITIONAL.into()),
            Some(TOME_ONLY.into())
        ]
    );

    // `--gold` #e0b84c and `--additional-action` #5cc4d0.
    let (gold, cyan) = ("rgb(224, 184, 76)", "rgb(92, 196, 208)");
    let colours: Vec<String> = pips
        .iter()
        .map(|pip| common::computed(pip, "background-color"))
        .collect();
    assert_eq!(colours, [gold, gold, gold, cyan, cyan]);
    let holed: Vec<bool> = pips
        .iter()
        .map(|pip| common::computed(pip, "mask-image") != "none")
        .collect();
    assert_eq!(holed, [false, false, false, false, true]);

    let first = pips[0].get_bounding_client_rect();
    assert!(first.width() > 0.0, "a pip is drawn");
    for pip in &pips {
        let rect = pip.get_bounding_client_rect();
        assert!(
            (rect.width() - first.width()).abs() < 0.1
                && (rect.height() - first.width()).abs() < 0.1,
            "one size, as wide as tall: {}x{} beside {}",
            rect.width(),
            rect.height(),
            first.width()
        );
    }
}

/// Each section of the skill band under the card, in order: its skill (from
/// its `skill-band-section--<skill>` class), its accessible name, its value,
/// and its background colour.
fn band_sections(block: &Element) -> Vec<(String, String, String, String)> {
    common::all(
        block,
        ".investigator-card .skill-band > .skill-band-section",
    )
    .iter()
    .map(|section| {
        let skill = section
            .class_list()
            .value()
            .split_whitespace()
            .find_map(|c| c.strip_prefix("skill-band-section--"))
            .unwrap_or_default()
            .to_owned();
        assert_eq!(
            common::count(section, &format!(".glyph--{skill}")),
            1,
            "the {skill} section draws the {skill} glyph"
        );
        (
            skill,
            section.get_attribute("aria-label").unwrap_or_default(),
            common::text_of(section, ".skill-band-value"),
            common::computed(section, "background-color"),
        )
    })
    .collect()
}

/// Roland's band: willpower, intellect, combat, agility, each on its skill's
/// colour (`--skill-willpower` `#5a66c2`, `--skill-intellect` `#c98526`,
/// `--skill-combat` `#b5412f`, `--skill-agility` `#379757`).
fn rolands_band() -> Vec<(String, String, String, String)> {
    [
        ("willpower", "3", "rgb(90, 102, 194)"),
        ("intellect", "3", "rgb(201, 133, 38)"),
        ("combat", "4", "rgb(181, 65, 47)"),
        ("agility", "2", "rgb(55, 151, 87)"),
    ]
    .into_iter()
    .map(|(skill, value, colour)| {
        (
            skill.to_owned(),
            format!("{skill} {value}"),
            value.to_owned(),
            colour.to_owned(),
        )
    })
    .collect()
}

#[wasm_bindgen_test]
async fn the_skill_band_reads_each_skill_on_its_colour() {
    let block = rolands_block().await;
    assert_eq!(band_sections(&block), rolands_band());
}

/// The composition the one open popover under `root` lists: its heading, then
/// each row's label and number.
fn open_composition(root: &Element) -> (String, Vec<(String, String)>) {
    assert_eq!(common::count(root, ".popover"), 1, "one popover is open");
    let popover = common::one(root, ".popover");
    let rows = common::all(&popover, ".composition-row")
        .iter()
        .map(|row| {
            (
                common::text_of(row, ".composition-label"),
                common::text_of(row, ".composition-amount"),
            )
        })
        .collect();
    (common::text_of(&popover, ".popover-title"), rows)
}

/// Roland with Beat Cop in play: each section, the three unmodified ones
/// included, opens its value's composition while the pointer is on it. No native tooltip shows over the popover.
#[wasm_bindgen_test]
async fn hovering_a_band_section_opens_its_values_composition() {
    common::inject_style();
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).as_card(ROLAND).at(HERE).in_play([BEAT_COP]))
        .open_turn(INV)
        .build();
    let root = common::mount_board(
        common::hello(state, EngineOutcome::Done),
        &cards::TEST_REGISTRY,
    )
    .await
    .root;
    let sections = common::all(&root, ".investigator-card .skill-band-section");
    let expected = [
        ("willpower 3", "Willpower 3", vec![("Printed", "3")]),
        ("intellect 3", "Intellect 3", vec![("Printed", "3")]),
        (
            "Combat 5: printed 4, Beat Cop +1",
            "Combat 5",
            vec![("Printed", "4"), ("Beat Cop", "+1")],
        ),
        ("agility 2", "Agility 2", vec![("Printed", "2")]),
    ];
    assert_eq!(sections.len(), expected.len());
    for (section, (name, heading, rows)) in sections.iter().zip(expected) {
        assert_eq!(section.get_attribute("aria-label").as_deref(), Some(name));
        assert!(
            !section.has_attribute("title") && common::absent(section, "[title]"),
            "{name}: neither the section nor anything in it titles itself"
        );

        common::hover(section).await;
        let rows = rows
            .into_iter()
            .map(|(label, amount)| (label.to_owned(), amount.to_owned()))
            .collect();
        assert_eq!(open_composition(&root), (heading.to_owned(), rows));
        common::unhover(section).await;
        assert!(common::absent(&root, ".popover"), "{name}: closed again");
    }
}

#[wasm_bindgen_test]
async fn the_skill_band_sits_below_the_card_and_spans_its_width() {
    let block = rolands_block().await;
    let slot = common::rect(&block, ".investigator-card .card-slot");
    let band = common::one(&block, ".investigator-card .skill-band");
    let rect = band.get_bounding_client_rect();

    assert!(
        (rect.top() - slot.bottom()).abs() < 1.0,
        "directly beneath the card: card bottom {}, band top {}",
        slot.bottom(),
        rect.top()
    );
    assert!(
        (rect.left() - slot.left()).abs() < 1.0 && (rect.width() - slot.width()).abs() < 1.0,
        "the card's width: card {}+{}, band {}+{}",
        slot.left(),
        slot.width(),
        rect.left(),
        rect.width()
    );
    // Four equal sections.
    let widths: Vec<f64> = common::all(&band, ".skill-band-section")
        .iter()
        .map(|section| section.get_bounding_client_rect().width())
        .collect();
    assert_eq!(widths.len(), 4, "four sections");
    assert!(
        widths.iter().all(|w| (w - rect.width() / 4.0).abs() < 1.0),
        "four equal quarters of {}: {widths:?}",
        rect.width()
    );
}

#[wasm_bindgen_test]
async fn the_skill_band_stays_when_the_image_fails() {
    let block = rolands_block().await;
    common::fail_image(&common::one(&block, ".investigator-card .card-slot img")).await;

    let band = common::one(&block, ".investigator-card .skill-band");
    assert!(common::shown(&band), "the band reads beneath the tile too");
    assert_eq!(band_sections(&block), rolands_band());
}

#[wasm_bindgen_test]
async fn the_ledger_leaves_the_skills_to_the_band() {
    let block = rolands_block().await;
    let ledger = common::one(&block, ".inv-ledger");
    assert!(common::absent(&ledger, ".inv-skill"));
    assert!(common::absent(&ledger, ".skill-icon"));
}

/// On a short window, 650 px tall (the dock's 40 % is 260 px), with a card in
/// hand holding the hand row's height, the card, its band and the ledger all
/// end within the dock's top row.
#[wasm_bindgen_test]
async fn the_card_band_and_ledger_fit_in_a_short_dock() {
    let block = rolands_block().await;
    let closest = |sel: &str| {
        block
            .closest(sel)
            .expect("closest")
            .unwrap_or_else(|| panic!("the block sits in a {sel}"))
    };
    let main: HtmlElement = wasm_bindgen::JsCast::unchecked_into(closest(".main-column"));
    main.style()
        .set_property("--dock-height", "260px")
        .expect("set the dock height");
    task::tick().await;

    let room = closest(".inv-zones-top").get_bounding_client_rect();
    for sel in [
        ".investigator-card .card-slot",
        ".investigator-card .skill-band",
        ".inv-ledger",
    ] {
        let el = common::rect(&block, sel);
        assert!(
            el.bottom() <= room.bottom() + 0.5,
            "{sel} ends at {} within the top row ending {}",
            el.bottom(),
            room.bottom(),
        );
    }
}

#[wasm_bindgen_test]
async fn the_ledger_sits_beside_the_card() {
    let block = rolands_block().await;
    let card = common::rect(&block, ".investigator-card");
    let ledger = common::rect(&block, ".inv-ledger");

    assert!(
        ledger.left() >= card.right(),
        "the ledger is to the card's right: card {}..{}, ledger {}",
        card.left(),
        card.right(),
        ledger.left()
    );
    assert!(
        ledger.height() > ledger.width() / 4.0,
        "a vertical ledger, not a bar: {}x{}",
        ledger.width(),
        ledger.height()
    );
}
