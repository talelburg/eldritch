//! Asserting the frame a deal of harm pushes, and assigning a deal for the
//! session's [`assign`](super::TestSession::assign) step.

use card_dsl::dsl::HarmKind;

use crate::action::{AssignedShare, InputResponse};
use crate::engine::{HarmAmount, InputKind, InputRequest, OptionId, OptionTarget};
use crate::state::{
    Assignment, Continuation, DamageSource, DealDamageFrame, DealDamageStep, HarmDeal,
    InvestigatorId, InvestigatorShare,
};
use crate::test_support::options;

/// A deal from `source` to `investigator` alone, assigned as `assignment`, for a
/// test that stages a deal's frame or its conditions.
#[must_use]
pub fn deal_to_one(
    source: DamageSource,
    investigator: InvestigatorId,
    assignment: Assignment,
) -> HarmDeal {
    HarmDeal {
        source,
        investigators: vec![InvestigatorShare {
            investigator,
            assignment,
        }],
        enemies: Vec::new(),
        by: None,
    }
}

/// Assert that `frame` is a deal of `damage` + `horror` to
/// `investigator` and nobody else, none of it assigned yet.
///
/// That is a [`DealDamage`](Continuation::DealDamage) frame at its
/// [`Distribute`](DealDamageStep::Distribute) step.
///
/// The one check each caller of the harm adapter makes that it routes its harm
/// through the deal; the walk from there is pinned once, on the kernel
/// adapter.
///
/// # Panics
///
/// Panics, printing `frame`, if it is anything else.
#[track_caller]
pub fn assert_deal(
    frame: Option<&Continuation>,
    investigator: InvestigatorId,
    damage: u8,
    horror: u8,
) {
    assert!(
        matches!(
            frame,
            Some(Continuation::DealDamage(DealDamageFrame {
                deal,
                step: DealDamageStep::Distribute { to_assign },
                ..
            })) if deal.enemies.is_empty()
                && *to_assign == [(investigator, HarmAmount::new(damage, horror))]
        ),
        "expected a DealDamage frame dealing {damage} damage + {horror} horror to \
         {investigator:?}, got {frame:?}",
    );
}

/// What one card is assigned of a deal, for
/// [`TestSession::assign`](super::TestSession::assign).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Share(HarmAmount);

impl Share {
    /// `damage` damage and no horror.
    #[must_use]
    pub fn damage(damage: u8) -> Self {
        Self::both(damage, 0)
    }

    /// `horror` horror and no damage.
    #[must_use]
    pub fn horror(horror: u8) -> Self {
        Self::both(0, horror)
    }

    /// `damage` damage and `horror` horror.
    #[must_use]
    pub fn both(damage: u8, horror: u8) -> Self {
        Self(HarmAmount::new(damage, horror))
    }
}

/// The answer that assigns each of `shares`, an option's id with its damage and
/// its horror, unchecked against any prompt.
///
/// It is for a test whose subject is the answer itself. A test that only means
/// to assign a deal takes [`TestSession::assign`](super::TestSession::assign).
#[must_use]
pub fn assign_by_id(shares: &[(u32, u8, u8)]) -> InputResponse {
    InputResponse::Assign {
        shares: shares
            .iter()
            .map(|&(option, damage, horror)| AssignedShare {
                option: OptionId(option),
                amount: HarmAmount::new(damage, horror),
            })
            .collect(),
    }
}

/// The answer that assigns `shares` of the deal `request` asks about.
///
/// # Panics
///
/// As [`TestSession::assign`](super::TestSession::assign) says, so that a test
/// naming a wrong assignment hears which card is wrong rather than a rejection.
#[track_caller]
pub(super) fn assign_response(
    request: &InputRequest,
    shares: &[(OptionTarget, Share)],
) -> InputResponse {
    let InputKind::Assign(asked) = request.kind else {
        panic!(
            "TestSession::assign: the session is not at a deal's assignment; its prompt is \
             {request:?}"
        );
    };
    let mut assigned = Vec::with_capacity(shares.len());
    for (i, (card, Share(amount))) in shares.iter().enumerate() {
        let Some(option) = options::options_at(request, card).next() else {
            panic!(
                "TestSession::assign: {card:?} is not offered any of the deal; the prompt offers \
                 {:?}",
                request.options
            );
        };
        assert!(
            shares[..i].iter().all(|(earlier, _)| earlier != card),
            "TestSession::assign: {card:?} is named twice",
        );
        assert!(
            !amount.is_zero(),
            "TestSession::assign: {card:?} is named with an empty share; leave it out",
        );
        assigned.push((option, *amount));
    }
    let named = |kind| -> u32 { assigned.iter().map(|(_, a)| u32::from(a.of(kind))).sum() };
    let (damage, horror) = (named(HarmKind::Damage), named(HarmKind::Horror));
    assert!(
        (damage, horror) == (u32::from(asked.damage), u32::from(asked.horror)),
        "TestSession::assign: the shares come to {damage} damage and {horror} horror, but the \
         deal asks for {} damage and {} horror (a kind no asset can take is not asked for)",
        asked.damage,
        asked.horror,
    );
    for (option, amount) in &assigned {
        let limit = option.limit.unwrap_or_default();
        assert!(
            amount.damage <= limit.damage && amount.horror <= limit.horror,
            "TestSession::assign: {:?} can take at most {limit}, not {amount}",
            option.label,
        );
    }
    InputResponse::Assign {
        shares: assigned
            .into_iter()
            .map(|(option, amount)| AssignedShare {
                option: option.id,
                amount,
            })
            .collect(),
    }
}
