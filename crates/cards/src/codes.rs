//! The codes of the printed cards that a test or production line names but that have no module under [`impls`](crate::impls).
//!
//! A card with an impl module is named by that module's `CODE`
//! (`cards::impls::knife::CODE`); a card without one is named here, so no
//! code is written as a literal. Each constant's code and name are the pinned
//! snapshot's, `data/arkhamdb-snapshot/pack/`.
//!
//! A player card here is not playable: [`REGISTRY`](crate::REGISTRY)'s
//! [`is_playable`](game_core::card_registry::CardRegistry::is_playable)
//! refuses it, and scenario start refuses a deck that holds it. The constants
//! a test uses *because* a card is unimplemented carry an `UNIMPLEMENTED_`
//! prefix, so none reads as a supported card.

use card_dsl::card_data::CardCode;

/// Random Basic Weakness (01000), the deckbuilder's placeholder for a drawn
/// basic weakness. It is not a card a player can be dealt.
pub const RANDOM_BASIC_WEAKNESS: CardCode = CardCode::from_static("01000");

/// Shotgun (01029), a Guardian asset deliberately left unimplemented.
pub const UNIMPLEMENTED_SHOTGUN: CardCode = CardCode::from_static("01029");

/// Magnifying Glass (01040), the level 1 version of Magnifying Glass 01030,
/// not implemented. TODO(#1678): its module's `CODE` replaces this.
pub const UNIMPLEMENTED_MAGNIFYING_GLASS_1: CardCode = CardCode::from_static("01040");

/// Roland Banks (01501), the Revised Core Set's printing of Roland Banks
/// 01001: its `rcore` entry's `duplicate_of`. Outside the corpus, so a deck
/// naming it is mapped to 01001.
pub const REVISED_CORE_ROLAND: CardCode = CardCode::from_static("01501");

/// .45 Automatic (01516), the Revised Core Set's printing of .45 Automatic
/// 01016: its `rcore` entry's `duplicate_of`. Outside the corpus, so a deck
/// naming it is mapped to 01016.
pub const REVISED_CORE_45_AUTOMATIC: CardCode = CardCode::from_static("01516");

/// Roland Banks (90024), the parallel Roland of `pack/parallel/btb.json`,
/// whose `alternate_of` is 01001. Outside the corpus.
pub const PARALLEL_ROLAND: CardCode = CardCode::from_static("90024");

/// Overzealous (03040), a basic weakness of The Path to Carcosa: its `ptc`
/// entry's `subtype_code` is `basicweakness`. Outside the corpus.
pub const OVERZEALOUS: CardCode = CardCode::from_static("03040");

/// Study (01111), The Gathering's starting location.
pub const STUDY: CardCode = CardCode::from_static("01111");

/// Hallway (01112), The Gathering's hub location.
pub const HALLWAY: CardCode = CardCode::from_static("01112");

/// Ghoul Priest (01116), The Gathering's set-aside enemy.
pub const GHOUL_PRIEST: CardCode = CardCode::from_static("01116");

/// Flesh-Eater (01118), an enemy in The Gathering's encounter set.
pub const FLESH_EATER: CardCode = CardCode::from_static("01118");

/// Icy Ghoul (01119), an enemy in The Gathering's encounter set.
pub const ICY_GHOUL: CardCode = CardCode::from_static("01119");

/// The Masked Hunter (01121b), the enemy on the back of The Midnight Masks'
/// first agenda.
pub const THE_MASKED_HUNTER: CardCode = CardCode::from_static("01121b");

/// Rivertown (01125), The Midnight Masks' starting location when the house has
/// burned down, and its one Central location.
pub const RIVERTOWN: CardCode = CardCode::from_static("01125");

/// Downtown (01131), Arkham Asylum: one of The Midnight Masks' two Downtowns.
pub const DOWNTOWN_ARKHAM_ASYLUM: CardCode = CardCode::from_static("01131");

/// Hunting Shadow (01135), a treachery.
pub const HUNTING_SHADOW: CardCode = CardCode::from_static("01135");

/// False Lead (01136), a treachery.
pub const FALSE_LEAD: CardCode = CardCode::from_static("01136");

/// "Wolf-Man" Drew (01137), a cultist The Midnight Masks can record.
pub const WOLF_MAN_DREW: CardCode = CardCode::from_static("01137");

/// Herman Collins (01138), a cultist The Midnight Masks can record.
pub const HERMAN_COLLINS: CardCode = CardCode::from_static("01138");

/// Peter Warren (01139), a cultist The Midnight Masks can record.
pub const PETER_WARREN: CardCode = CardCode::from_static("01139");

/// Ruth Turner (01141), a cultist The Midnight Masks can record.
pub const RUTH_TURNER: CardCode = CardCode::from_static("01141");

/// Swarm of Rats (01159), an enemy in the Rats encounter set.
pub const SWARM_OF_RATS: CardCode = CardCode::from_static("01159");

/// Ghoul Minion (01160), an enemy in the Ghouls encounter set.
pub const GHOUL_MINION: CardCode = CardCode::from_static("01160");

/// Ravenous Ghoul (01161), an enemy in the Ghouls encounter set.
pub const RAVENOUS_GHOUL: CardCode = CardCode::from_static("01161");

/// Hunting Nightgaunt (01172), an enemy. TODO(#1683): its module's `CODE`
/// replaces this.
pub const HUNTING_NIGHTGAUNT: CardCode = CardCode::from_static("01172");

/// Jenny's Twin .45s (02010), a neutral asset from The Dunwich Legacy
/// with no impl module.
pub const JENNYS_TWIN_45S: CardCode = CardCode::from_static("02010");

/// Fire Axe (02032), a Survivor asset from The Dunwich Legacy,
/// deliberately left unimplemented.
pub const UNIMPLEMENTED_FIRE_AXE: CardCode = CardCode::from_static("02032");

/// Thrall (02086), an enemy from The Dunwich Legacy whose Spawn clause isn't
/// modelled. TODO(#1794): model it.
pub const UNIMPLEMENTED_THRALL: CardCode = CardCode::from_static("02086");

/// Finding A Way Inside (02122), an act from The Miskatonic Museum.
pub const FINDING_A_WAY_INSIDE: CardCode = CardCode::from_static("02122");

/// Servant of Many Mouths (02224), an enemy from Blood on the Altar.
pub const SERVANT_OF_MANY_MOUTHS: CardCode = CardCode::from_static("02224");
