//! The five hand-built decks The Gathering's walks and playouts seat: test
//! data, each a 30-card list with its investigator's signatures and a basic
//! weakness fixed in the list where the card back says *"1 random basic
//! weakness"*, as the 2016 Learn to Play's decks do.
//!
//! Every list has the structure of the Learn to Play's *"Investigator Starter
//! Decks"* sidebar (p. 4, transcribed verbatim in
//! `data/learn-to-play/starter_decks.md`): one copy of each of the ten
//! primary-class level-0 titles, one of each of the ten secondary-class
//! level-0 titles, two each of Knife 01086, Flashlight 01087 and Emergency
//! Cache 01088, and two each of two neutral skills — 10 + 10 + 6 + 4 = 30.
//! Every card is level 0, as that page's note requires: *"When building these
//! starter decks, do not include these upgraded versions."*
//!
//! They aren't arkham.build's starter decks, which the server's import tests
//! use: Daisy's, Skids' and Agnes' swap a neutral skill, and Wendy's lists its
//! cards in another order. A game seats an imported decklist; these stand in
//! for one so the walks stay as they were written.

use card_dsl::card_data::CardCode;
use game_core::action::RosterEntry;
use game_core::state::InvestigatorRecord;

/// An investigator's hand-built deck: the counted cards and signatures, and
/// the basic weakness fixed in the list.
pub(crate) struct HandBuiltDeck {
    /// The investigator card's code.
    pub(crate) investigator: CardCode,
    /// One copy of each signature card the investigator's *"Deckbuilding
    /// Requirements"* name, outside the deck size.
    pub(crate) signatures: &'static [CardCode],
    /// The 30 cards counted toward the deck size, a second copy written out as
    /// a repeated code.
    pub(crate) cards: &'static [CardCode],
    /// The **fixed weakness**: the basic weakness the deck holds in place of
    /// *"1 random basic weakness"*, as the Learn to Play decks do.
    pub(crate) weakness: CardCode,
}

impl HandBuiltDeck {
    /// This deck as a campaign seats it: its cards, then its signatures, then
    /// the basic weaknesses its investigator's `record` keeps.
    pub(crate) fn seated(&self, record: &InvestigatorRecord) -> RosterEntry {
        RosterEntry {
            investigator: self.investigator.clone(),
            deck: self
                .cards
                .iter()
                .chain(self.signatures)
                .chain(&record.basic_weaknesses)
                .cloned()
                .collect(),
        }
    }

    /// The roster entry seating this deck with its fixed weakness.
    pub(crate) fn roster_entry(&self) -> RosterEntry {
        self.seated(&InvestigatorRecord {
            basic_weaknesses: vec![self.weakness.clone()],
            ..InvestigatorRecord::default()
        })
    }
}

/// The five hand-built decks, in card order.
pub(crate) const HAND_BUILT_DECKS: &[HandBuiltDeck] = &[ROLAND, DAISY, SKIDS, AGNES, WENDY];

/// Roland Banks 01001's hand-built deck.
///
/// **Source:** inspired by the 2016 Learn to Play's Investigator Starter Decks,
/// p. 4 (`data/learn-to-play/starter_decks.md`), whose Roland deck it is.
///
/// **Differences:** Silver Twilight Acolyte 01102 is the fixed weakness in
/// place of the book's Paranoia 01097, for a weakness that bites in The
/// Gathering.
///
/// **Skills:** the book's Guts 01089 and Manual Dexterity 01092: agility 2 is
/// his lowest skill, and the book takes willpower over the tied intellect 3.
///
/// **Requirements**, from his card back: *"Deck Size: 30. Deckbuilding
/// Options: Guardian cards (\[guardian\]) level 0-5, Seeker cards (\[seeker\])
/// level 0-2, Neutral cards level 0-5. Deckbuilding Requirements (do not count
/// toward deck size): Roland's .38 Special, Cover Up, 1 random basic
/// weakness."*
pub(crate) const ROLAND: HandBuiltDeck = HandBuiltDeck {
    investigator: CardCode::from_static("01001"),
    signatures: &[
        CardCode::from_static("01006"), // Roland's .38 Special
        CardCode::from_static("01007"), // Cover Up
    ],
    cards: &[
        CardCode::from_static("01016"), // .45 Automatic
        CardCode::from_static("01017"), // Physical Training
        CardCode::from_static("01018"), // Beat Cop
        CardCode::from_static("01019"), // First Aid
        CardCode::from_static("01020"), // Machete
        CardCode::from_static("01021"), // Guard Dog
        CardCode::from_static("01022"), // Evidence!
        CardCode::from_static("01023"), // Dodge
        CardCode::from_static("01024"), // Dynamite Blast
        CardCode::from_static("01025"), // Vicious Blow
        CardCode::from_static("01030"), // Magnifying Glass
        CardCode::from_static("01031"), // Old Book of Lore
        CardCode::from_static("01032"), // Research Librarian
        CardCode::from_static("01033"), // Dr. Milan Christopher
        CardCode::from_static("01034"), // Hyperawareness
        CardCode::from_static("01035"), // Medical Texts
        CardCode::from_static("01036"), // Mind over Matter
        CardCode::from_static("01037"), // Working a Hunch
        CardCode::from_static("01038"), // Barricade
        CardCode::from_static("01039"), // Deduction
        CardCode::from_static("01086"),
        CardCode::from_static("01086"), // Knife
        CardCode::from_static("01087"),
        CardCode::from_static("01087"), // Flashlight
        CardCode::from_static("01088"),
        CardCode::from_static("01088"), // Emergency Cache
        CardCode::from_static("01089"),
        CardCode::from_static("01089"), // Guts
        CardCode::from_static("01092"),
        CardCode::from_static("01092"), // Manual Dexterity
    ],
    weakness: CardCode::from_static("01102"), // Silver Twilight Acolyte
};

/// Daisy Walker 01002's hand-built deck.
///
/// **Source:** inspired by the 2016 Learn to Play's Investigator Starter Decks,
/// p. 4 (`data/learn-to-play/starter_decks.md`), which gives no Daisy deck: this
/// one applies the book's structure to her classes.
///
/// **Differences:** the whole list is ours, with Paranoia 01097 as the fixed
/// weakness.
///
/// **Skills:** Overpower 01091 and Manual Dexterity 01092, for her two lowest
/// skills, combat 2 and agility 2.
///
/// **Requirements**, from her card back: *"Deck Size: 30. Deckbuilding
/// Options: Seeker cards (\[seeker\]) level 0-5, Mystic cards (\[mystic\]) level
/// 0-2, Neutral cards level 0-5. Deckbuilding Requirements (do not count toward
/// deck size): Daisy’s Tote Bag, The Necronomicon (John Dee Translation), 1
/// random basic weakness."*
pub(crate) const DAISY: HandBuiltDeck = HandBuiltDeck {
    investigator: CardCode::from_static("01002"),
    signatures: &[
        CardCode::from_static("01008"), // Daisy's Tote Bag
        CardCode::from_static("01009"), // The Necronomicon
    ],
    cards: &[
        CardCode::from_static("01030"), // Magnifying Glass
        CardCode::from_static("01031"), // Old Book of Lore
        CardCode::from_static("01032"), // Research Librarian
        CardCode::from_static("01033"), // Dr. Milan Christopher
        CardCode::from_static("01034"), // Hyperawareness
        CardCode::from_static("01035"), // Medical Texts
        CardCode::from_static("01036"), // Mind over Matter
        CardCode::from_static("01037"), // Working a Hunch
        CardCode::from_static("01038"), // Barricade
        CardCode::from_static("01039"), // Deduction
        CardCode::from_static("01058"), // Forbidden Knowledge
        CardCode::from_static("01059"), // Holy Rosary
        CardCode::from_static("01060"), // Shrivelling
        CardCode::from_static("01061"), // Scrying
        CardCode::from_static("01062"), // Arcane Studies
        CardCode::from_static("01063"), // Arcane Initiate
        CardCode::from_static("01064"), // Drawn to the Flame
        CardCode::from_static("01065"), // Ward of Protection
        CardCode::from_static("01066"), // Blinding Light
        CardCode::from_static("01067"), // Fearless
        CardCode::from_static("01086"),
        CardCode::from_static("01086"), // Knife
        CardCode::from_static("01087"),
        CardCode::from_static("01087"), // Flashlight
        CardCode::from_static("01088"),
        CardCode::from_static("01088"), // Emergency Cache
        CardCode::from_static("01091"),
        CardCode::from_static("01091"), // Overpower
        CardCode::from_static("01092"),
        CardCode::from_static("01092"), // Manual Dexterity
    ],
    weakness: CardCode::from_static("01097"), // Paranoia
};

/// "Skids" O'Toole 01003's hand-built deck.
///
/// **Source:** inspired by the 2016 Learn to Play's Investigator Starter Decks,
/// p. 4 (`data/learn-to-play/starter_decks.md`), which gives no Skids deck: this
/// one applies the book's structure to his classes.
///
/// **Differences:** the whole list is ours, with Mob Enforcer 01101 as the
/// fixed weakness.
///
/// **Skills:** Guts 01089 for his lowest skill, willpower 2, and Perception
/// 01090 for intellect 3 over Overpower 01091 for the tied combat 3, because
/// his weapons cover combat.
///
/// **Requirements**, from his card back: *"Deck Size: 30. Deckbuilding
/// Options: Rogue cards (\[rogue\]) level 0-5, Guardian cards (\[guardian\]) level
/// 0-2, Neutral cards level 0-5. Deckbuilding Requirements (do not count toward
/// deck size): On the Lam, Hospital Debts, 1 random basic weakness."*
pub(crate) const SKIDS: HandBuiltDeck = HandBuiltDeck {
    investigator: CardCode::from_static("01003"),
    signatures: &[
        CardCode::from_static("01010"), // On the Lam
        CardCode::from_static("01011"), // Hospital Debts
    ],
    cards: &[
        CardCode::from_static("01044"), // Switchblade
        CardCode::from_static("01045"), // Burglary
        CardCode::from_static("01046"), // Pickpocketing
        CardCode::from_static("01047"), // .41 Derringer
        CardCode::from_static("01048"), // Leo De Luca
        CardCode::from_static("01049"), // Hard Knocks
        CardCode::from_static("01050"), // Elusive
        CardCode::from_static("01051"), // Backstab
        CardCode::from_static("01052"), // Sneak Attack
        CardCode::from_static("01053"), // Opportunist
        CardCode::from_static("01016"), // .45 Automatic
        CardCode::from_static("01017"), // Physical Training
        CardCode::from_static("01018"), // Beat Cop
        CardCode::from_static("01019"), // First Aid
        CardCode::from_static("01020"), // Machete
        CardCode::from_static("01021"), // Guard Dog
        CardCode::from_static("01022"), // Evidence!
        CardCode::from_static("01023"), // Dodge
        CardCode::from_static("01024"), // Dynamite Blast
        CardCode::from_static("01025"), // Vicious Blow
        CardCode::from_static("01086"),
        CardCode::from_static("01086"), // Knife
        CardCode::from_static("01087"),
        CardCode::from_static("01087"), // Flashlight
        CardCode::from_static("01088"),
        CardCode::from_static("01088"), // Emergency Cache
        CardCode::from_static("01089"),
        CardCode::from_static("01089"), // Guts
        CardCode::from_static("01090"),
        CardCode::from_static("01090"), // Perception
    ],
    weakness: CardCode::from_static("01101"), // Mob Enforcer
};

/// Agnes Baker 01004's hand-built deck.
///
/// **Source:** inspired by the 2016 Learn to Play's Investigator Starter Decks,
/// p. 4 (`data/learn-to-play/starter_decks.md`), which gives no Agnes deck: this
/// one applies the book's structure to her classes.
///
/// **Differences:** the whole list is ours, with Haunted 01098 as the fixed
/// weakness.
///
/// **Skills:** Perception 01090 and Overpower 01091, for her two lowest
/// skills, intellect 2 and combat 2.
///
/// **Requirements**, from her card back: *"Deck Size: 30. Deckbuilding
/// Options: Mystic cards (\[mystic\]) level 0-5, Survivor cards (\[survivor\])
/// level 0-2, Neutral cards level 0-5. Deckbuilding Requirements (do not count
/// toward deck size): Heirloom of Hyperborea, Dark Memory, 1 random basic
/// weakness."*
pub(crate) const AGNES: HandBuiltDeck = HandBuiltDeck {
    investigator: CardCode::from_static("01004"),
    signatures: &[
        CardCode::from_static("01012"), // Heirloom of Hyperborea
        CardCode::from_static("01013"), // Dark Memory
    ],
    cards: &[
        CardCode::from_static("01058"), // Forbidden Knowledge
        CardCode::from_static("01059"), // Holy Rosary
        CardCode::from_static("01060"), // Shrivelling
        CardCode::from_static("01061"), // Scrying
        CardCode::from_static("01062"), // Arcane Studies
        CardCode::from_static("01063"), // Arcane Initiate
        CardCode::from_static("01064"), // Drawn to the Flame
        CardCode::from_static("01065"), // Ward of Protection
        CardCode::from_static("01066"), // Blinding Light
        CardCode::from_static("01067"), // Fearless
        CardCode::from_static("01072"), // Leather Coat
        CardCode::from_static("01073"), // Scavenging
        CardCode::from_static("01074"), // Baseball Bat
        CardCode::from_static("01075"), // Rabbit's Foot
        CardCode::from_static("01076"), // Stray Cat
        CardCode::from_static("01077"), // Dig Deep
        CardCode::from_static("01078"), // Cunning Distraction
        CardCode::from_static("01079"), // "Look what I found!"
        CardCode::from_static("01080"), // Lucky!
        CardCode::from_static("01081"), // Survival Instinct
        CardCode::from_static("01086"),
        CardCode::from_static("01086"), // Knife
        CardCode::from_static("01087"),
        CardCode::from_static("01087"), // Flashlight
        CardCode::from_static("01088"),
        CardCode::from_static("01088"), // Emergency Cache
        CardCode::from_static("01090"),
        CardCode::from_static("01090"), // Perception
        CardCode::from_static("01091"),
        CardCode::from_static("01091"), // Overpower
    ],
    weakness: CardCode::from_static("01098"), // Haunted
};

/// Wendy Adams 01005's hand-built deck.
///
/// **Source:** inspired by the 2016 Learn to Play's Investigator Starter Decks,
/// p. 4 (`data/learn-to-play/starter_decks.md`), whose Wendy deck it is.
///
/// **Differences:** none; Amnesia 01096 is the book's own weakness.
///
/// **Skills:** the book's Overpower 01091, for her lowest skill, combat 1, and
/// Unexpected Courage 01093, whose two wild icons back any test.
///
/// **Requirements**, from her card back: *"Deck Size: 30. Deckbuilding
/// Options: Survivor cards (\[survivor\]) level 0-5, Rogue cards (\[rogue\]) level
/// 0-2, Neutral cards level 0-5. Deckbuilding Requirements (do not count toward
/// deck size): Wendy's Amulet, Abandoned and Alone, 1 random basic weakness."*
pub(crate) const WENDY: HandBuiltDeck = HandBuiltDeck {
    investigator: CardCode::from_static("01005"),
    signatures: &[
        CardCode::from_static("01014"), // Wendy's Amulet
        CardCode::from_static("01015"), // Abandoned and Alone
    ],
    cards: &[
        CardCode::from_static("01072"), // Leather Coat
        CardCode::from_static("01073"), // Scavenging
        CardCode::from_static("01074"), // Baseball Bat
        CardCode::from_static("01075"), // Rabbit's Foot
        CardCode::from_static("01076"), // Stray Cat
        CardCode::from_static("01077"), // Dig Deep
        CardCode::from_static("01078"), // Cunning Distraction
        CardCode::from_static("01079"), // "Look what I found!"
        CardCode::from_static("01080"), // Lucky!
        CardCode::from_static("01081"), // Survival Instinct
        CardCode::from_static("01044"), // Switchblade
        CardCode::from_static("01045"), // Burglary
        CardCode::from_static("01046"), // Pickpocketing
        CardCode::from_static("01047"), // .41 Derringer
        CardCode::from_static("01048"), // Leo De Luca
        CardCode::from_static("01049"), // Hard Knocks
        CardCode::from_static("01050"), // Elusive
        CardCode::from_static("01051"), // Backstab
        CardCode::from_static("01052"), // Sneak Attack
        CardCode::from_static("01053"), // Opportunist
        CardCode::from_static("01086"),
        CardCode::from_static("01086"), // Knife
        CardCode::from_static("01087"),
        CardCode::from_static("01087"), // Flashlight
        CardCode::from_static("01088"),
        CardCode::from_static("01088"), // Emergency Cache
        CardCode::from_static("01091"),
        CardCode::from_static("01091"), // Overpower
        CardCode::from_static("01093"),
        CardCode::from_static("01093"), // Unexpected Courage
    ],
    weakness: CardCode::from_static("01096"), // Amnesia
};
