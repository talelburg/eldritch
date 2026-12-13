//! Asserting the deal frame an effect's harm pushes, and assigning a deal for
//! the session's [`assign`](super::TestSession::assign) step.

use card_dsl::dsl::HarmKind;

use crate::action::InputResponse;
use crate::card_registry::CardRegistry;
use crate::engine::{self, ApplyResult, EngineOutcome, InputRequest, OptionTarget, Registries};
use crate::event::Event;
use crate::state::{
    Continuation, DamageSource, DealDamageFrame, DealDamageStep, GameState, InvestigatorId,
};
use crate::test_support::resolver;

/// Assert that `frame` is an effect's deal of `damage` + `horror` to
/// `investigator`, none of it assigned yet.
///
/// That is a [`DealDamage`](Continuation::DealDamage) frame with source
/// [`Effect`](DamageSource::Effect) at its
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
pub fn assert_effect_deal(
    frame: Option<&Continuation>,
    investigator: InvestigatorId,
    damage: u8,
    horror: u8,
) {
    assert!(
        matches!(
            frame,
            Some(Continuation::DealDamage(DealDamageFrame {
                investigator: dealt_to,
                source: DamageSource::Effect,
                step: DealDamageStep::Distribute {
                    remaining_damage,
                    remaining_horror,
                },
                ..
            })) if *dealt_to == investigator
                && *remaining_damage == damage
                && *remaining_horror == horror
        ),
        "expected an effect's DealDamage frame dealing {damage} damage + {horror} horror \
         to {investigator:?}, got {frame:?}",
    );
}

/// What one card is assigned of a deal, for
/// [`TestSession::assign`](super::TestSession::assign).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Share {
    damage: u8,
    horror: u8,
}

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
        Self { damage, horror }
    }

    fn of(self, kind: HarmKind) -> u8 {
        match kind {
            HarmKind::Damage => self.damage,
            HarmKind::Horror => self.horror,
        }
    }
}

/// How far the deal at the top of the stack has got: what is left to assign of
/// each kind, and what is assigned.
///
/// Two deals asked one after the other never share one while the first has an
/// assigned point, because a deal's first prompt has no point of the kind it
/// asks about assigned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Progress {
    damage: KindProgress,
    horror: KindProgress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KindProgress {
    remaining: u32,
    assigned: u32,
}

impl Progress {
    /// Where the deal `state` rests at stands, or `None` if it rests at no
    /// deal's assignment.
    fn of(state: &GameState) -> Option<Self> {
        let frame = deal_being_assigned(state)?;
        let DealDamageStep::Distribute {
            remaining_damage,
            remaining_horror,
        } = frame.step
        else {
            return None;
        };
        let of = |kind, remaining| KindProgress {
            remaining: u32::from(remaining),
            assigned: frame.assignment.total(kind),
        };
        Some(Self {
            damage: of(HarmKind::Damage, remaining_damage),
            horror: of(HarmKind::Horror, remaining_horror),
        })
    }

    /// Move one point of `kind` from left to assigned.
    fn assign_one(&mut self, kind: HarmKind) {
        let progress = match kind {
            HarmKind::Damage => &mut self.damage,
            HarmKind::Horror => &mut self.horror,
        };
        progress.remaining -= 1;
        progress.assigned += 1;
    }
}

/// The deal whose assignment `state` rests at, if it rests at one.
fn deal_being_assigned(state: &GameState) -> Option<&DealDamageFrame> {
    match state.continuations.top() {
        Some(Continuation::DealDamage(frame))
            if matches!(frame.step, DealDamageStep::Distribute { .. }) =>
        {
            Some(frame)
        }
        _ => None,
    }
}

/// One point of a deal, and the card it is assigned to.
#[derive(Debug)]
struct Point {
    card: OptionTarget,
    kind: HarmKind,
}

/// A checked assignment of the deal a session rests at, ready to answer the
/// engine's prompts for it.
#[derive(Debug)]
pub(super) struct DealAnswer {
    /// Damage before horror, as the engine asks, and within each kind the
    /// assets' points before the investigator's.
    points: Vec<Point>,
    /// The anchor of the investigator the deal is dealt to.
    investigator: OptionTarget,
    /// Where the deal stands before the first point.
    start: Progress,
}

impl DealAnswer {
    /// Check `shares` against the deal `state` rests at.
    ///
    /// # Panics
    ///
    /// As [`TestSession::assign`](super::TestSession::assign) says.
    #[track_caller]
    pub(super) fn new(
        state: &GameState,
        cards: &CardRegistry,
        shares: &[(OptionTarget, Share)],
    ) -> Self {
        let (Some(frame), Some(start)) = (deal_being_assigned(state), Progress::of(state)) else {
            panic!(
                "TestSession::assign: the session is not at a deal's assignment; its top frame \
                 is {:?}",
                state.continuations.top(),
            );
        };
        let investigator = state.investigators[&frame.investigator].card_anchor();

        // What each asset can still take, what this deal has already assigned
        // it included.
        let assigned = |kind, instance| {
            let assets = match kind {
                HarmKind::Damage => &frame.assignment.asset_damage,
                HarmKind::Horror => &frame.assignment.asset_horror,
            };
            assets.get(&instance).copied().unwrap_or(0)
        };
        let assets: Vec<(OptionTarget, Share)> =
            engine::build_soakers(state, cards, frame.investigator)
                .into_iter()
                .map(|soaker| {
                    let id = soaker.instance;
                    let limit = Share::both(
                        soaker.remaining_health - assigned(HarmKind::Damage, id),
                        soaker.remaining_sanity - assigned(HarmKind::Horror, id),
                    );
                    (OptionTarget::CardInstance(id), limit)
                })
                .collect();

        // A kind no asset can take is the investigator's with nothing asked.
        let asked = |kind, remaining| {
            if assets.iter().any(|(_, limit)| limit.of(kind) > 0) {
                remaining
            } else {
                0
            }
        };
        let asked_damage = asked(HarmKind::Damage, start.damage.remaining);
        let asked_horror = asked(HarmKind::Horror, start.horror.remaining);

        for (i, (card, share)) in shares.iter().enumerate() {
            assert!(
                *card == investigator || assets.iter().any(|(asset, _)| asset == card),
                "TestSession::assign: {card:?} is not offered any of the deal; the cards that \
                 can take some are {investigator:?} and {assets:?}",
            );
            assert!(
                shares[..i].iter().all(|(earlier, _)| earlier != card),
                "TestSession::assign: {card:?} is named twice",
            );
            assert!(
                *share != Share::both(0, 0),
                "TestSession::assign: {card:?} is named with an empty share; leave it out",
            );
        }
        let named = |kind| -> u32 { shares.iter().map(|(_, s)| u32::from(s.of(kind))).sum() };
        let (damage, horror) = (named(HarmKind::Damage), named(HarmKind::Horror));
        assert!(
            (damage, horror) == (asked_damage, asked_horror),
            "TestSession::assign: the shares come to {damage} damage and {horror} horror, but \
             the deal asks for {asked_damage} damage and {asked_horror} horror (a kind no asset \
             can take is not asked for)",
        );
        for (card, limit) in &assets {
            for (_, share) in shares.iter().filter(|(named, _)| named == card) {
                assert!(
                    share.damage <= limit.damage && share.horror <= limit.horror,
                    "TestSession::assign: {card:?} can take at most {limit:?}, not {share:?}",
                );
            }
        }

        let mut points = Vec::new();
        for kind in [HarmKind::Damage, HarmKind::Horror] {
            let (own, assets): (Vec<_>, Vec<_>) =
                shares.iter().partition(|(card, _)| *card == investigator);
            for (card, share) in assets.into_iter().chain(own) {
                points.extend((0..share.of(kind)).map(|_| Point {
                    card: card.clone(),
                    kind,
                }));
            }
        }
        Self {
            points,
            investigator,
            start,
        }
    }

    /// Answer the deal's prompts from `request`, the first, applying the
    /// points back to back.
    ///
    /// Once every asset is full the engine stops asking about a kind and
    /// assigns the rest of it to the investigator. A point it doesn't ask
    /// about must therefore be named for the investigator, which is why theirs
    /// are answered last.
    ///
    /// A rejected answer hands back `state` as it was before the first point,
    /// as one answer for the whole deal would.
    ///
    /// # Panics
    ///
    /// Panics if the engine doesn't ask about a point named for an asset.
    pub(super) fn apply(
        self,
        state: GameState,
        request: InputRequest,
        registries: Registries,
    ) -> ApplyResult {
        let before = state.clone();
        let mut expected = self.start;
        let mut events: Vec<Event> = Vec::new();
        let mut state = state;
        let mut outcome = EngineOutcome::AwaitingInput { request };
        for Point { card, kind } in self.points {
            match &outcome {
                EngineOutcome::AwaitingInput { request }
                    if Progress::of(&state) == Some(expected) =>
                {
                    let id = resolver::sole_option_at(request, &card, "TestSession::assign");
                    let answer = resolver::answer(request, InputResponse::PickSingle(id));
                    let result = engine::apply(state, answer, registries);
                    if matches!(result.outcome, EngineOutcome::Rejected { .. }) {
                        return ApplyResult {
                            state: before,
                            ..result
                        };
                    }
                    state = result.state;
                    events.extend(result.events);
                    outcome = result.outcome;
                }
                _ => assert!(
                    card == self.investigator,
                    "TestSession::assign: the engine stopped asking with a point of {kind:?} \
                     left for {card:?}, so it assigned that point to the investigator",
                ),
            }
            expected.assign_one(kind);
        }
        ApplyResult {
            state,
            events,
            outcome,
        }
    }
}
