//! Server-side id minting: campaign and game ids, and the entropy a game draws
//! from outside its seed.
//!
//! The `CampaignId` and `GameId` types live in `protocol` (they are part of
//! the client/server contract). Generation uses `uuid`, a persistence concern,
//! so it stays here rather than in the wasm-safe `protocol` crate.

use protocol::{CampaignId, GameId};
use uuid::Uuid;

/// Generate a fresh random campaign id (UUID v4): the client reads a
/// campaign's link as one.
#[must_use]
pub(crate) fn random_campaign_id() -> CampaignId {
    CampaignId::new(Uuid::new_v4().to_string())
}

/// Generate a fresh random game id (UUID v4).
#[must_use]
pub(crate) fn random_game_id() -> GameId {
    GameId::new(Uuid::new_v4().to_string())
}

/// Generate a fresh random RNG seed for a new game's setup shuffle.
///
/// game-core is host-agnostic (no I/O, compiles to wasm), so entropy is the
/// host's job; we reuse `uuid`'s getrandom-backed v4 generator (already a
/// dependency for [`random_game_id`]) and take the high 64 bits of its 122
/// random bits. The fixed 4-bit version nibble sits in that high word, so the
/// seed carries ~60 uniformly-random bits — ample for per-game uniqueness
/// (collision ≈ 2⁻⁶⁰). The seed is one of the game's creation inputs, which
/// are stored, so a reload deals the same game.
#[must_use]
pub(crate) fn random_seed() -> u64 {
    Uuid::new_v4().as_u64_pair().0
}

/// A random index below `bound`, from entropy of its own rather than a game's
/// seed. For a draw whose result is stored, so no reload repeats it.
///
/// The low 62 bits of a v4 UUID are random, so the modulo's bias is on the
/// order of `bound` in 2⁶².
///
/// # Panics
///
/// If `bound` is 0.
#[must_use]
pub(crate) fn random_index(bound: usize) -> usize {
    let low = Uuid::new_v4().as_u64_pair().1;
    let bound = u64::try_from(bound).expect("a usize fits u64");
    usize::try_from(low % bound).expect("an index below a usize fits usize")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn random_indices_reach_every_index_below_the_bound() {
        let drawn: BTreeSet<usize> = (0..1_000).map(|_| random_index(10)).collect();
        assert_eq!(drawn, (0..10).collect());
    }

    #[test]
    fn random_ids_are_distinct() {
        assert_ne!(random_game_id(), random_game_id());
        assert_ne!(random_campaign_id(), random_campaign_id());
    }

    #[test]
    fn random_seeds_are_distinct() {
        // Two creations must not collide on the same setup shuffle.
        assert_ne!(random_seed(), random_seed());
    }
}
