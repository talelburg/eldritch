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

/// Random Basic Weakness (01000), the deckbuilder's placeholder for a drawn
/// basic weakness. It is not a card a player can be dealt.
pub const RANDOM_BASIC_WEAKNESS: &str = "01000";

/// Shotgun (01029), a Guardian asset deliberately left unimplemented.
pub const UNIMPLEMENTED_SHOTGUN: &str = "01029";

/// Hot Streak (01057), a Rogue event deliberately left unimplemented.
pub const UNIMPLEMENTED_HOT_STREAK: &str = "01057";

/// Bulletproof Vest (01094), a neutral asset with no impl module, printing 4
/// health and no sanity.
pub const BULLETPROOF_VEST: &str = "01094";

/// Study (01111), The Gathering's starting location.
pub const STUDY: &str = "01111";

/// Hallway (01112), The Gathering's hub location.
pub const HALLWAY: &str = "01112";

/// Ghoul Priest (01116), The Gathering's set-aside enemy.
pub const GHOUL_PRIEST: &str = "01116";

/// Flesh-Eater (01118), an enemy in The Gathering's encounter set.
pub const FLESH_EATER: &str = "01118";

/// Icy Ghoul (01119), an enemy in The Gathering's encounter set.
pub const ICY_GHOUL: &str = "01119";

/// Hunting Shadow (01135), a treachery.
pub const HUNTING_SHADOW: &str = "01135";

/// False Lead (01136), a treachery.
pub const FALSE_LEAD: &str = "01136";

/// Swarm of Rats (01159), an enemy in the Rats encounter set.
pub const SWARM_OF_RATS: &str = "01159";

/// Ghoul Minion (01160), an enemy in the Ghouls encounter set.
pub const GHOUL_MINION: &str = "01160";

/// Ravenous Ghoul (01161), an enemy in the Ghouls encounter set.
pub const RAVENOUS_GHOUL: &str = "01161";

/// Acolyte (01169), an enemy.
pub const ACOLYTE: &str = "01169";

/// Wizard of the Order (01170), an enemy.
pub const WIZARD_OF_THE_ORDER: &str = "01170";

/// Jenny's Twin .45s (02010), a neutral asset from The Dunwich Legacy
/// with no impl module.
pub const JENNYS_TWIN_45S: &str = "02010";

/// Fire Axe (02032), a Survivor asset from The Dunwich Legacy,
/// deliberately left unimplemented.
pub const UNIMPLEMENTED_FIRE_AXE: &str = "02032";

/// Finding A Way Inside (02122), an act from The Miskatonic Museum.
pub const FINDING_A_WAY_INSIDE: &str = "02122";

/// Servant of Many Mouths (02224), an enemy from Blood on the Altar.
pub const SERVANT_OF_MANY_MOUTHS: &str = "02224";
