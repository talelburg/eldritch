//! Which abilities each card has right now, and which constants reach an
//! investigator, an enemy or a location.
//!
//! What a card has is the text printed on the side of it that is in effect, less
//! a blanked text box, plus what other cards grant it. Each section below takes
//! one part of that, then the constants.
//!
//! # The side in effect
//!
//! A double-sided card prints text on both faces, and only one of them is in
//! effect at a time. For a location the switch is [`Location::revealed`], and
//! `glossary/Location_Cards.md` puts it as a **reading instruction** rather
//! than as a state flag:
//!
//! > Locations enter play in an "unrevealed" state, so that the side with no
//! > shroud value and/or clue value is faceup. **Do not read the "revealed"
//! > side at this time.**
//!
//! So: **a location's `back_text` abilities apply while it is unrevealed, and
//! its front's while it is revealed.** The Parlor 01115 is the corpus's first
//! card to need the distinction — its unrevealed back reads *"The entrance to
//! the Parlor is blocked by a darkly glowing unfathomable barrier. You cannot
//! move into the Parlor."*, and act 01109b lifts it by revealing (*"The
//! barrier blocking passage into the parlor has vanished. Reveal the
//! Parlor."*).
//!
//! # Why a mechanism rather than a hardcode
//!
//! **20 locations in Core + Dunwich carry `back_text`, and every one of the 20
//! is about movement.** Nineteen are movement *restrictions*, and they split
//! seven / twelve:
//!
//! - **Seven unconditional** — Parlor 01115, Dormitories 02052, Faculty Offices
//!   02054/02055, Alchemy Labs 02057, Museum Halls 02127, Ascending Path 02283
//!   — each a bare *"You cannot move into X."* that needs nothing beyond this
//!   module and a `LocationConstant::InvestigatorMovementBlocked`.
//! - **Twelve conditional** — Train Car 02167-02174, Engine Car 02175-02177,
//!   The Edge of the Universe 02321 — each gating on discovered clues. A
//!   constant carries a condition
//!   ([`ConstantAbility::condition`](card_dsl::dsl::ConstantAbility::condition)),
//!   but no [`Condition`] says these yet. TODO(#821): the conditions they
//!   print. It does not block this.
//!
//! The twentieth, Sentinel Peak 02284, is the one that is not a restriction:
//! *"As an additional cost to move to Sentinel Peak, the investigators must
//! spend 2 \[`per_investigator`\] clues, as a group"* — a movement **cost**, which
//! is `InvestigatorConstant::ExtraActionCost`'s shape rather than a block.
//!
//! One caveat on the seven, since it is the reason the survey is a survey and
//! not a licence: **02127's back carries a second clause this module does not
//! serve** — *"Museum Entrance gains: '\[action\]: Test \[combat\] (5) to
//! attempt to break down the door to the Museum. If you are successful,
//! immediately advance to Act 1b.'"* — a granted ability (below), which works
//! without a special case: its back grants to a different location, and the
//! side choice is already inside [`AbilityView::printed_in_effect`]. Its
//! *restriction* clause is unconditional; the card is not.
//!
//! # Why not "unrevealed ⇒ unenterable"
//!
//! That is not a rule — the same entry makes entry the thing that *reveals*:
//! *"The first time a location is entered by an investigator, that location is
//! revealed by turning it to its other side and placing a number of clues on
//! it equal to its clue value."* So the Attic 01113 and the Cellar 01114 enter
//! play unrevealed and are revealed **by** being entered
//! (`dispatch::actions::r#move::resume_move_enter`, which reveals before the
//! entered-location Forced window, so their front-side Forced abilities see a
//! revealed location). Only a location that prints a barrier on its back has
//! one.
//!
//! # Why every reader funnels through here
//!
//! An ability is named across a suspension by an [`AbilityAddress`] — a
//! candidate minted by a scan is re-resolved by address when it fires. Front
//! and back are different vectors, so a scan that picks a side and a resolve
//! that picks the other would fire the wrong ability. One choice, made in one
//! place, is what keeps the address meaningful.
//!
//! # Granted abilities
//!
//! A card can have abilities that are not printed on it — `glossary/Gains.md`:
//! *"If a card gains a characteristic (such as an icon, a trait, a keyword, or
//! ability text), the card functions as if it possesses the gained
//! characteristic."*, and *""Gained" characteristics are not considered to be
//! "printed" on the card."*
//!
//! So [`for_source`] returns the side-in-effect **printed** abilities plus
//! whatever the board **grants**. The grants are collected by the
//! [`AbilityView`] from each granter's printed abilities
//! ([`AbilityView::printed_in_effect`]), not from its merged ones — a grant
//! cannot be granted, which is what leaves the addressing with a fixed vector to
//! index.
//! `docs/adr/0014-a-granted-ability-is-a-constant-effect-swept-off-the-board.md`
//! has the argument.
//!
//! # Which constants reach something
//!
//! One sweep decides whom a constant affects, for every reader:
//! [`AbilityView::reaching_investigator`], [`AbilityView::reaching_enemy`] and
//! [`AbilityView::reaching_location`] ask every card on the [active
//! walk](board::walk_active), so a constant on an enemy or a location reaches
//! an investigator as one on their own card does. The sweep matches the effect
//! first, then the audience, and the condition last. Three constants are read
//! outside it: a grant, which the view collects as above because the sweep
//! reads what a card has been granted; the text-box blank below; and *"cannot
//! leave play"*, which [`cannot_leave_play`] asks one card about itself.
//!
//! # Blanked text
//!
//! The printed half answers *nothing* for an investigator card whose text box
//! is blanked: Stubborn Detective 01103's *"treat your investigator as if his
//! or her printed text box were blank (except for \[\[Traits\]\])"*. Because
//! the blank lives in [`AbilityView::printed_in_effect`], every reader sees it
//! at once, the elder sign included (`modified_value::elder_sign_outcome`
//! reads through [`for_source`]), and granted abilities survive it, as
//! `glossary/Blank.md` requires: *"Text and/or icons gained from another
//! source are not blanked."*
//!
//! # One walk per read
//!
//! A card's grants and its blank both come from *other* cards on the board,
//! so answering one card means looking at all of them. The [`AbilityView`]
//! does that look once: it walks the board, keeps every grant and every
//! blank, and then answers any card from what it kept. A reader that asks
//! about many cards builds one view, with [`AbilityView::new`] or
//! [`AbilityView::in_context`], and asks it per card, so the read is linear in
//! the board rather than quadratic. A reader that asks about one card calls a
//! free function such as [`for_source`], which builds a view for the one
//! question.
//!
//! The view borrows the state, so the borrow checker will not let it outlive a
//! mutation, and nothing it holds is stored on `GameState` (ADR 0005).
//!
//! [`Location::revealed`]: crate::state::Location::revealed

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{
    Ability, Condition, ConstantEffect, EnemyAudience, EnemyConstant, GrantTarget,
    InitiatedAbility, InvestigatorAudience, InvestigatorConstant, LocationConstant,
};

use crate::card_registry::CardRegistry;
use crate::engine::board::{self, BoardCard, Placement};
use crate::engine::evaluator::{self, EvalContext};
use crate::engine::modified_value::ReadContext;
use crate::state::{
    AbilityAddress, AbilitySource, CandidateSource, CardInstanceId, EnemyId, GameState,
    InvestigatorId, LocationId,
};

/// The abilities in effect on the location `id`: its back's while it is
/// unrevealed, its front's while it is revealed.
///
/// `None` when `id` is not in play, or when the side in effect implements
/// nothing — the same *"this card implements nothing"* signal `abilities_for`
/// gives, kept so the callers that reject on it keep their reason.
#[must_use]
pub(crate) fn location_abilities(
    state: &GameState,
    reg: &CardRegistry,
    id: LocationId,
) -> Option<&'static [Ability]> {
    let location = state.locations.get(&id)?;
    if location.revealed {
        reg.abilities_for(&location.code)
    } else {
        reg.back_abilities_for(&location.code)
    }
}

/// The abilities in effect on the card behind `source`, for a reader that asks
/// about one card: [`AbilityView::for_source`] on a view built for the one
/// question. A reader asking about many cards builds one [`AbilityView`] and
/// asks it per card instead.
#[must_use]
pub(crate) fn for_source(
    state: &GameState,
    reg: &CardRegistry,
    source: AbilitySource,
    code: &CardCode,
) -> Option<Vec<(AbilityAddress, Ability)>> {
    AbilityView::new(state, reg).for_source(source, code)
}

/// Every card's abilities in effect, from one walk over the board.
///
/// A card's printed abilities are its own, but its grants and its blank come
/// from other cards on the board. Building the view walks the board once (the
/// [active walk](board::walk_active), so an eliminated investigator's cards
/// grant and blank nothing) and keeps three things: the cards walked, every
/// grant printed on one, in walk order, and every text-box blank with its
/// card's placement. Every question about a card is then answered from those
/// without walking again.
///
/// It answers any source, not only the cards on the walk: an eliminated
/// investigator's card, which the trigger scan still reads, and an act or
/// agenda named by an event's code rather than the deck's.
///
/// It answers in one [`ReadContext`], which a *"while investigating"* on any
/// constant is asked in: a grant's and a blank's here, and through
/// [`condition_holds`](Self::condition_holds) the reader's own.
///
/// The view borrows the state, so it cannot outlive a mutation; nothing it
/// holds is stored on `GameState`.
pub(crate) struct AbilityView<'a> {
    state: &'a GameState,
    reg: &'a CardRegistry,
    context: ReadContext,
    /// Every card in play but an eliminated investigator's, in walk order.
    active: Vec<BoardCard<'a>>,
    /// Every constant `BlankText` printed on a card in play.
    blanks: Vec<CollectedBlank>,
    /// Every grant printed on a card in play, in walk order.
    grants: Vec<CollectedGrant<'a>>,
}

/// One constant `ConstantEffect::Grant` printed on a card in play, as the view
/// collected it.
struct CollectedGrant<'a> {
    /// The card it is printed on.
    granter: AbilitySource,
    /// That card's code, which an [`AbilityAddress::Granted`] names.
    granter_code: &'a CardCode,
    /// Its index among the granter's printed abilities.
    ability: u8,
    to: &'static GrantTarget,
    condition: Option<&'static Condition>,
    abilities: &'static [Ability],
}

/// One constant `InvestigatorConstant::BlankText` printed on a card in play, as
/// the view collected it.
struct CollectedBlank {
    /// The card it is printed on.
    blanker: AbilitySource,
    /// Where that card sits, which `who` is read against.
    placement: Placement,
    who: InvestigatorAudience,
    condition: Option<&'static Condition>,
}

/// A constant that reaches what a reader asked about.
pub(crate) struct Reaching<'a, T> {
    /// The card that has the constant, printed on it or granted to it.
    pub(crate) card: BoardCard<'a>,
    /// What the reader's matcher made of the constant's effect.
    pub(crate) value: T,
}

impl<T> Reaching<'_, T> {
    /// The card instance that has the constant, for a reader that marks the
    /// constant used, or names it, by instance.
    ///
    /// By instance rather than by [`AbilitySource`], because
    /// [`Act`](AbilitySource::Act) and [`Agenda`](AbilitySource::Agenda) name
    /// *the current* one: keyed by those, a new act would inherit the old one's
    /// mark. No location, enemy, act or agenda in the snapshot prints such a
    /// constant.
    #[must_use]
    pub(crate) fn marked_instance(&self) -> CardInstanceId {
        self.card.source.instance().unwrap_or_else(|| {
            unreachable!(
                "marked_instance: a constant marked or named by card instance must be on a card \
                 instance, as every_constant_used_by_instance_is_on_a_card_with_one proves for \
                 the corpus; {:?} is none",
                self.card.source
            )
        })
    }
}

impl<'a> AbilityView<'a> {
    /// The view the live game gives: its context is the test in flight, if
    /// any. What every reader but a modified value asks through.
    #[must_use]
    pub(crate) fn new(state: &'a GameState, reg: &'a CardRegistry) -> Self {
        Self::in_context(state, reg, ReadContext::from_state(state))
    }

    /// Walk the board once, keeping every grant and every blank, for a read
    /// made in `context`: a modified value is asked in one its caller names,
    /// which need not be the live game's.
    #[must_use]
    pub(crate) fn in_context(
        state: &'a GameState,
        reg: &'a CardRegistry,
        context: ReadContext,
    ) -> Self {
        let active = board::walk_active(state);
        // Each card's front, read once: a blanker is recognised by its raw
        // front whatever its side (so a blank cannot be blanked, and the read
        // cannot recurse), and a card other than a location prints its front.
        let fronts: Vec<Option<&'static [Ability]>> = active
            .iter()
            .map(|card| reg.abilities_for(card.code()))
            .collect();
        let blanks = active
            .iter()
            .zip(&fronts)
            .flat_map(|(card, front)| {
                front
                    .unwrap_or_default()
                    .iter()
                    .filter_map(Ability::as_constant)
                    .filter_map(|constant| match constant.effect {
                        ConstantEffect::Investigators {
                            who,
                            effect: InvestigatorConstant::BlankText,
                        } => Some(CollectedBlank {
                            blanker: card.source,
                            placement: card.placement,
                            who,
                            condition: constant.condition.as_ref(),
                        }),
                        _ => None,
                    })
            })
            .collect();
        let mut view = Self {
            state,
            reg,
            context,
            active: Vec::new(),
            blanks,
            grants: Vec::new(),
        };
        for (card, front) in active.iter().zip(fronts) {
            // The granter's printed abilities in effect, its front already
            // read above. A blanked granter grants nothing, since its grant
            // is printed text.
            let printed = view.printed_side(card.source, || front);
            // Numbered before the constants are picked out: an
            // `AbilityAddress::Granted` names the grant by its index among all
            // the granter's printed abilities.
            for (idx, ability) in printed.into_iter().flatten().enumerate() {
                let Some(constant) = ability.as_constant() else {
                    continue;
                };
                let ConstantEffect::Grant { to, abilities } = &constant.effect else {
                    continue;
                };
                view.grants.push(CollectedGrant {
                    granter: card.source,
                    granter_code: card.code(),
                    ability: u8::try_from(idx).unwrap_or(u8::MAX),
                    to,
                    condition: constant.condition.as_ref(),
                    abilities,
                });
            }
        }
        view.active = active;
        view
    }

    /// The abilities in effect on the card behind `source`: the ones
    /// **printed** on the side of it that is in effect, plus the ones other
    /// cards **grant** it.
    ///
    /// Returns `None` when the card implements nothing *and* is granted
    /// nothing — preserving `abilities_for`'s *"this card implements
    /// nothing"* signal for the callers that reject on it. The `None` means
    /// *"no printed **and** no granted abilities"*, which is the same
    /// rejection those callers want.
    ///
    /// Each ability comes paired with its [`AbilityAddress`] — how to name it
    /// again after a suspension. Callers scan the pairs and carry the address,
    /// never the position: the merged vector is a function of game state, so
    /// a position in it is not an identity (ADR 0014).
    #[must_use]
    pub(crate) fn for_source(
        &self,
        source: AbilitySource,
        code: &CardCode,
    ) -> Option<Vec<(AbilityAddress, Ability)>> {
        let printed = self.printed_in_effect(source, code);
        let granted = self.granted_to(source, code);
        if printed.is_none() && granted.is_empty() {
            return None;
        }
        let mut out = addressed_as_printed(printed.unwrap_or_default());
        out.extend(granted);
        Some(out)
    }

    /// The state this view reads.
    #[must_use]
    pub(crate) fn state(&self) -> &'a GameState {
        self.state
    }

    /// The card registry this view reads.
    #[must_use]
    pub(crate) fn registry(&self) -> &'a CardRegistry {
        self.reg
    }

    /// [`for_source`](Self::for_source) for a [`CandidateSource`]. A play
    /// source — a card in hand or on top of the discard pile
    /// ([`CandidateSource::is_play`]) — is a card being *played*, never a
    /// board card with two faces, so it reads the front — and nothing grants
    /// to a card out of play, so every address it yields is
    /// [`AbilityAddress::Printed`].
    #[must_use]
    pub(crate) fn for_candidate_source(
        &self,
        source: CandidateSource,
        code: &CardCode,
    ) -> Option<Vec<(AbilityAddress, Ability)>> {
        match source.ability() {
            Some(source) => self.for_source(source, code),
            None => Some(addressed_as_printed(self.reg.abilities_for(code)?)),
        }
    }

    /// The card instance whose
    /// [`InvestigatorConstant::PlayTopmostEventInDiscardPile`] lets
    /// `investigator` play the topmost event of their discard pile, if one
    /// does: Wendy's Amulet 01014's *"You may play the topmost event in your
    /// discard pile as if it were in your hand."* The first in sweep order when
    /// several would (no corpus deck can hold two: the Amulet is a signature
    /// card). Whether the top card is an event is the play paths' question
    /// (`legality::play_source_available`), not this reader's.
    #[must_use]
    pub(crate) fn discard_play_permission(
        &self,
        investigator: InvestigatorId,
    ) -> Option<CardInstanceId> {
        self.reaching_investigator(investigator, |effect| {
            (*effect == InvestigatorConstant::PlayTopmostEventInDiscardPile).then_some(())
        })
        .first()
        .map(Reaching::marked_instance)
    }

    /// Whether a constant's
    /// [`condition`](card_dsl::dsl::ConstantAbility::condition) holds, read in
    /// this view's context: `true` for a constant with none.
    ///
    /// `you` is the investigator the constant reaches or the controller of the
    /// card it reaches, and `source` is the card that has the constant ("this
    /// card").
    ///
    /// **Ask it last**, once the constant's effect and audience both match. A
    /// condition may read a modified value, and asking about a constant that
    /// contributes nothing to the read would re-enter that read.
    ///
    /// Folds the *"a condition needing a 'you' against `None` does not hold"*
    /// rule through [`try_condition`]: an unanswerable condition is a condition
    /// that does not hold, never one that silently holds.
    ///
    /// A [`Condition::Native`] gets no [`ReadContext`], so a modified value it
    /// reads is read against the live game, not in this view's context.
    #[must_use]
    fn condition_holds(
        &self,
        condition: Option<&Condition>,
        you: Option<InvestigatorId>,
        source: AbilitySource,
    ) -> bool {
        condition.is_none_or(|condition| {
            try_condition(self.state, self.reg, self.context, condition, you, source)
                .unwrap_or(false)
        })
    }

    /// The constants that reach `investigator` and that `wanted` takes, in walk
    /// order. `wanted` answers `None` for an effect its reader doesn't want.
    ///
    /// `investigator` is the "you" of a constant's condition.
    #[must_use]
    pub(crate) fn reaching_investigator<T>(
        &self,
        investigator: InvestigatorId,
        wanted: impl Fn(&InvestigatorConstant) -> Option<T>,
    ) -> Vec<Reaching<'a, T>> {
        self.sweep(Some(investigator), |effect, placement| match effect {
            ConstantEffect::Investigators { who, effect } => wanted(effect)
                .filter(|_| investigator_reached(self.state, placement, *who, investigator)),
            _ => None,
        })
    }

    /// The constants that reach `enemy` and that `wanted` takes, in walk order.
    /// An enemy has no "you", so a condition that needs one does not hold.
    #[must_use]
    pub(crate) fn reaching_enemy<T>(
        &self,
        enemy: EnemyId,
        wanted: impl Fn(&EnemyConstant) -> Option<T>,
    ) -> Vec<Reaching<'a, T>> {
        self.sweep(None, |effect, placement| match effect {
            ConstantEffect::Enemies { who, effect } => {
                wanted(effect).filter(|_| enemy_reached(self.state, placement, *who, enemy))
            }
            _ => None,
        })
    }

    /// The constants that affect `location` and that `wanted` takes, in walk
    /// order. A location has no "you", so a condition that needs one does not
    /// hold.
    #[must_use]
    pub(crate) fn reaching_location<T>(
        &self,
        location: LocationId,
        wanted: impl Fn(&LocationConstant) -> Option<T>,
    ) -> Vec<Reaching<'a, T>> {
        self.sweep(None, |effect, placement| match effect {
            ConstantEffect::Location(effect) => {
                wanted(effect).filter(|_| location_reached(placement, location))
            }
            _ => None,
        })
    }

    /// The one sweep that decides whether a constant applies: every constant in
    /// effect on a card on the active walk, printed there or granted, that
    /// `matching` takes and whose condition then holds.
    ///
    /// `matching` checks the effect and the audience. **The condition is
    /// checked last**, so it may read a value the sweep's own reader computes
    /// from other constants without looping: that read never comes back to this
    /// one. ADR 0014 lists the conditions that would loop.
    fn sweep<T>(
        &self,
        you: Option<InvestigatorId>,
        matching: impl Fn(&ConstantEffect, Placement) -> Option<T>,
    ) -> Vec<Reaching<'a, T>> {
        let mut out = Vec::new();
        for card in &self.active {
            let abilities = self.for_source(card.source, card.code());
            for (_, ability) in abilities.iter().flatten() {
                let Some(constant) = ability.as_constant() else {
                    continue;
                };
                let Some(value) = matching(&constant.effect, card.placement) else {
                    continue;
                };
                if self.condition_holds(constant.condition.as_ref(), you, card.source) {
                    out.push(Reaching { card: *card, value });
                }
            }
        }
        out
    }

    /// The abilities **printed** on the side of `source` that is in effect,
    /// and none at all on an investigator card whose text box is blanked
    /// ([`text_box_blanked`](Self::text_box_blanked)).
    ///
    /// The grants this view collects come from these, never from
    /// [`for_source`](Self::for_source). Two things follow, and ADR 0014
    /// leans on both: **a grant cannot itself be granted**, so there is no
    /// fixed point to iterate to and no termination argument to make; and an
    /// [`AbilityAddress::Granted`] indexes a vector that is a pure function of
    /// `(code, side, blanked)`, which is what makes the address sound. A blank
    /// empties the vector rather than reindexing it, so an address is either
    /// the ability it named or nothing.
    ///
    /// A blanked card that *grants* stops granting, since its grant is printed
    /// text (`glossary/Blank.md`: *"A card's text box includes: traits,
    /// keywords, card text and abilities."*). No corpus investigator card
    /// grants anything.
    ///
    /// TODO(#829): a granted grant does not apply. Promoting it means a
    /// bounded fixed point and an address that can name a chain, and it wants
    /// a card that prints one.
    #[must_use]
    fn printed_in_effect(
        &self,
        source: AbilitySource,
        code: &CardCode,
    ) -> Option<&'static [Ability]> {
        self.printed_side(source, || self.reg.abilities_for(code))
    }

    /// [`printed_in_effect`](Self::printed_in_effect) with the card's front
    /// supplied by the caller, read only for a card that is not a location:
    /// the one place the side in effect and the blank are chosen. Building
    /// the view reads it with the fronts it has already looked up.
    #[must_use]
    fn printed_side(
        &self,
        source: AbilitySource,
        front: impl FnOnce() -> Option<&'static [Ability]>,
    ) -> Option<&'static [Ability]> {
        if let AbilitySource::Location(id) = source {
            return location_abilities(self.state, self.reg, id);
        }
        let printed = front()?;
        // `Some(empty)` rather than `None`: the card still implements
        // something, it is only blanked, so a caller rejecting on `None` would
        // give the wrong reason ("unimplemented card").
        if self.text_box_blanked(source) {
            return Some(&[]);
        }
        Some(printed)
    }

    /// Whether `source` is an investigator card an in-effect
    /// [`InvestigatorConstant::BlankText`] blanks. Stubborn Detective 01103: *"While
    /// Stubborn Detective is at your location, treat your investigator as if
    /// his or her printed text box were blank (except for \[\[Traits\]\])."*,
    /// where `glossary/You_Your.md` reads the "you": *"This clause identifies
    /// "you" as any investigator at his location."* The ruling agrees
    /// (<https://arkhamdb.com/card/01103>): *"His static ability affects each
    /// investigator in his location (not just the bearer)."*
    ///
    /// A blanker is recognised by its **raw** printed front, never by
    /// [`printed_in_effect`](Self::printed_in_effect) or
    /// [`for_source`](Self::for_source): so a blank cannot be blanked, and
    /// the read cannot recurse. Blanking a blanker (Mind Wipe 01068 on the
    /// Detective) is not modelled.
    ///
    /// A blank's condition is asked of each investigator it would reach, who
    /// is its "you". It is asked while the view is still collecting the
    /// grants, so one that reads a modified value would build another view and
    /// loop (ADR 0014). No card's blank has a condition.
    ///
    /// Only abilities are blanked. Skills, health and sanity are investigator
    /// stats rather than abilities, and traits are card metadata, so none of
    /// them passes through here and all read unchanged.
    #[must_use]
    fn text_box_blanked(&self, source: AbilitySource) -> bool {
        let AbilitySource::InPlay(id) = source else {
            return false;
        };
        if self.blanks.is_empty() {
            return false;
        }
        let Some(inv) = self
            .state
            .investigators
            .values()
            .find(|inv| inv.investigator_card.instance_id == id)
        else {
            return false;
        };
        self.blanks.iter().any(|blank| {
            investigator_reached(self.state, blank.placement, blank.who, inv.id)
                && self.condition_holds(blank.condition, Some(inv.id), blank.blanker)
        })
    }

    /// Every ability the board currently grants the card behind `recipient`.
    ///
    /// The grants are the [`ConstantEffect::Grant`]s the view collected. In a
    /// grant's [`condition`](card_dsl::dsl::ConstantAbility::condition), "this
    /// card" is the granter and "you" the recipient's controller.
    ///
    /// A `SelfCard` grant is addressed by the granter's source, a `Card` grant
    /// by `recipient_code`. The granted abilities land in the walk's order
    /// (ADR 0018), which is deterministic. Nothing depends on that order for
    /// identity (an address names the granter, not a position), but a stable
    /// enumeration keeps the turn menu stable between reads.
    #[must_use]
    fn granted_to(
        &self,
        recipient: AbilitySource,
        recipient_code: &CardCode,
    ) -> Vec<(AbilityAddress, Ability)> {
        // Who "you" is for the recipient, and `None` when nobody controls it
        // — Lita Chantler 01117 sitting in the Parlor is the case that exists.
        // A condition needing a "you" does not hold against `None`; a
        // board-global one is answered anyway. (ADR 0014.) Found only once a
        // conditioned grant addresses the recipient, since finding it walks
        // the board.
        let mut you: Option<Option<InvestigatorId>> = None;
        let mut out = Vec::new();
        for grant in &self.grants {
            let addressed = match grant.to {
                GrantTarget::SelfCard => grant.granter == recipient,
                GrantTarget::Card(code) => code == recipient_code,
            };
            if !addressed {
                continue;
            }
            if grant.condition.is_some() {
                let you = *you.get_or_insert_with(|| controller_of(self.state, recipient));
                if !self.condition_holds(grant.condition, you, grant.granter) {
                    continue;
                }
            }
            for (sub, granted_ability) in grant.abilities.iter().enumerate() {
                out.push((
                    AbilityAddress::Granted {
                        granter: grant.granter_code.clone(),
                        ability: grant.ability,
                        sub: u8::try_from(sub).unwrap_or(u8::MAX),
                    },
                    granted_ability.clone(),
                ));
            }
        }
        out
    }
}

/// Whether a constant whose audience is `who`, on a card sitting at `placement`,
/// reaches `investigator`.
fn investigator_reached(
    state: &GameState,
    placement: Placement,
    who: InvestigatorAudience,
    investigator: InvestigatorId,
) -> bool {
    match who {
        InvestigatorAudience::Controller => placement.investigator() == Some(investigator),
        InvestigatorAudience::AtSourceLocation => {
            let here = placement.location(state);
            here.is_some()
                && state
                    .investigators
                    .get(&investigator)
                    .is_some_and(|inv| inv.current_location == here)
        }
    }
}

/// Whether a constant whose audience is `who`, on a card sitting at `placement`,
/// reaches `enemy`.
fn enemy_reached(
    state: &GameState,
    placement: Placement,
    who: EnemyAudience,
    enemy: EnemyId,
) -> bool {
    match who {
        EnemyAudience::Each => true,
        EnemyAudience::AtSourceLocation => {
            let here = placement.location(state);
            here.is_some()
                && state
                    .enemies
                    .get(&enemy)
                    .is_some_and(|enemy| enemy.current_location == here)
        }
        EnemyAudience::Attached => placement == Placement::EnemyAttachment(enemy),
    }
}

/// Whether a [`LocationConstant`] on a card sitting at `placement` affects
/// `location`: the card is that location, or is attached to it.
///
/// TODO(#826): a card put into play *at* a location
/// ([`Placement::AtLocation`]) is not attached to it, so its location constants
/// don't reach that location. Lita Chantler 01117 is the only such card and has
/// none.
fn location_reached(placement: Placement, location: LocationId) -> bool {
    placement == Placement::Location(location)
        || placement == Placement::LocationAttachment(location)
}

/// [`AbilityView::for_candidate_source`] on a view built for the one question.
#[must_use]
pub(crate) fn for_candidate_source(
    state: &GameState,
    reg: &CardRegistry,
    source: CandidateSource,
    code: &CardCode,
) -> Option<Vec<(AbilityAddress, Ability)>> {
    AbilityView::new(state, reg).for_candidate_source(source, code)
}

/// [`AbilityView::reaching_investigator`] on a view built for the one question.
#[must_use]
pub(crate) fn reaching_investigator<'a, T>(
    state: &'a GameState,
    reg: &'a CardRegistry,
    investigator: InvestigatorId,
    wanted: impl Fn(&InvestigatorConstant) -> Option<T>,
) -> Vec<Reaching<'a, T>> {
    AbilityView::new(state, reg).reaching_investigator(investigator, wanted)
}

/// Whether any constant that `wanted` takes reaches `investigator`, for a reader
/// that asks yes or no.
#[must_use]
pub(crate) fn any_reaching_investigator(
    state: &GameState,
    reg: &CardRegistry,
    investigator: InvestigatorId,
    wanted: impl Fn(&InvestigatorConstant) -> bool,
) -> bool {
    !reaching_investigator(state, reg, investigator, |effect| {
        wanted(effect).then_some(())
    })
    .is_empty()
}

/// Whether any constant that `wanted` takes affects `location`, for a reader
/// that asks yes or no.
#[must_use]
pub(crate) fn any_reaching_location(
    state: &GameState,
    reg: &CardRegistry,
    location: LocationId,
    wanted: impl Fn(&LocationConstant) -> bool,
) -> bool {
    !AbilityView::new(state, reg)
        .reaching_location(location, |effect| wanted(effect).then_some(()))
        .is_empty()
}

/// Whether the card instance `id` is currently forbidden from leaving play: an
/// in-effect [`ConstantEffect::CannotLeavePlay`] on it whose condition holds.
/// The Necronomicon 01009: *"It cannot leave play while it has 1 or more horror
/// on it."* `false` for an instance not on the board.
///
/// The condition is read with the card as its source and its controller as
/// "you", so a condition needing a "you" does not
/// hold for a card nobody controls. The only corpus carrier sits in a threat
/// area, which has a controller.
#[must_use]
pub(crate) fn cannot_leave_play(state: &GameState, reg: &CardRegistry, id: CardInstanceId) -> bool {
    let Some((card, placement)) = board::find_instance(state, id) else {
        return false;
    };
    let source = AbilitySource::InPlay(id);
    let view = AbilityView::new(state, reg);
    view.for_source(source, &card.code)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(_, ability)| ability.into_constant())
        .any(|constant| {
            constant.effect == ConstantEffect::CannotLeavePlay
                && view.condition_holds(
                    constant.condition.as_ref(),
                    placement.investigator(),
                    source,
                )
        })
}

/// Whether an event `owner` owns goes to the bottom of their deck rather than
/// their discard pile: an [`InvestigatorConstant::PlaceEventsOnBottomOfDeck`]
/// reaches `owner`. Wendy's Amulet 01014: *"**Forced** - After you play an
/// event or discard an event from play: Place it on the bottom of your deck
/// instead of in your discard pile."*
///
/// Read by owner, not by who played or discarded it: the pile an event goes to
/// is its owner's (`glossary/Ownership_and_Control.md`: *"If a card would enter
/// an out-of-play area that does not belong to the card's owner, the card is
/// physically placed in its owner's equivalent out-of-play area instead."*),
/// so *"your deck"* is the owner's. No ruling settles another player's event;
/// in solo the readings coincide.
///
/// The two placements that read it are a played event's, at RR Appendix I
/// step 4 (`cards::dispose_play_from_hand`), and an event's leaving play
/// (`leave_play`'s owner filing). TODO(#366): general replacement machinery,
/// once a second card changes where an event goes.
#[must_use]
pub(crate) fn events_go_to_bottom_of_deck(
    state: &GameState,
    reg: &CardRegistry,
    owner: InvestigatorId,
) -> bool {
    any_reaching_investigator(state, reg, owner, |effect| {
        *effect == InvestigatorConstant::PlaceEventsOnBottomOfDeck
    })
}

/// [`AbilityView::discard_play_permission`] on a view built for the one
/// question.
#[must_use]
pub(crate) fn discard_play_permission(
    state: &GameState,
    reg: &CardRegistry,
    investigator: InvestigatorId,
) -> Option<CardInstanceId> {
    AbilityView::new(state, reg).discard_play_permission(investigator)
}

/// Pair each of a card's printed abilities with the address that names it.
#[must_use]
fn addressed_as_printed(abilities: &[Ability]) -> Vec<(AbilityAddress, Ability)> {
    abilities
        .iter()
        .enumerate()
        .map(|(idx, ability)| {
            (
                AbilityAddress::Printed(u8::try_from(idx).unwrap_or(u8::MAX)),
                ability.clone(),
            )
        })
        .collect()
}

/// **The one place an [`AbilityAddress`] becomes an ability.**
///
/// Always an [`InitiatedAbility`]: only one that initiates is ever offered or
/// fired, so an address naming any other kind resolves to `None`.
///
/// Re-derives rather than remembers: a granted ability whose granter has left
/// play, or whose condition has flipped, is simply not in the list any more and
/// resolves to `None`. A candidate holding such an address lapses through
/// machinery that already exists (`lapse_reason`), and a resolve path that
/// re-looks-up gets the ability the address *names* rather than whatever
/// currently sits at some position.
#[must_use]
pub(crate) fn resolve(
    state: &GameState,
    reg: &CardRegistry,
    source: CandidateSource,
    code: &CardCode,
    address: &AbilityAddress,
) -> Option<InitiatedAbility> {
    for_candidate_source(state, reg, source, code)?
        .into_iter()
        .find(|(candidate, _)| candidate == address)
        .and_then(|(_, ability)| ability.into_initiated())
}

/// The investigator controlling the card behind `source`, or `None` when
/// nobody does.
///
/// `glossary/Ownership_and_Control.md` splits control from ownership, and this
/// is the control half: a location, an enemy, the act, the agenda, and a card
/// put into play *at* a location are all controlled by the scenario rather than
/// by a player.
#[must_use]
fn controller_of(state: &GameState, source: AbilitySource) -> Option<InvestigatorId> {
    let (_, placement) = board::find_instance(state, source.instance()?)?;
    placement.investigator()
}

/// [`AbilityView::condition_holds`]'s three-valued core: `None` means *"this
/// condition needs a 'you' and there is none"*.
///
/// Three-valued rather than two because *"cannot be asked"* and *"asked and
/// false"* are the same answer **only while no condition inverts another**. A
/// `Condition::Not`-style combinator would have to propagate the `None` rather
/// than invert it, or a negated unanswerable condition would come back `true`;
/// keeping the shape three-valued is what leaves that trap already sprung.
fn try_condition(
    state: &GameState,
    cards: &CardRegistry,
    context: ReadContext,
    condition: &Condition,
    you: Option<InvestigatorId>,
    source: AbilitySource,
) -> Option<bool> {
    match condition {
        // Board-global: no "you" to bind, so it is answerable for an
        // uncontrolled recipient — which is the whole case the Parlor 01115's
        // grant serves.
        Condition::ControlStatus { code, status } => {
            Some(evaluator::card_control_status(state, code) == *status)
        }
        // A property of the read, not of anybody: no "you" to bind, and asked
        // of the context rather than the test in flight, since a value read
        // *outside a test* leaves the bonus out even during one. An executed
        // effect asks `eval_condition`, which answers from the live game.
        Condition::SkillTestKind(kind) => Some(context == ReadContext::DuringTest(*kind)),
        other => {
            let you = you?;
            let eval_ctx = EvalContext::for_controller_with_source(you, source);
            Some(evaluator::eval_condition(state, cards, &eval_ctx, other))
        }
    }
}
