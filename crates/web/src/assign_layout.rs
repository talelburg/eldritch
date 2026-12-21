//! The layout of an assign prompt: how much of the deal the player has put on
//! each card, before they confirm it.
//!
//! The layout is this client's own ([`AssignLayout`]): nothing of it is sent
//! until Confirm, and no other account sees it. The player builds it with the
//! `+` and `−` buttons on the cards the prompt offers, and the prompt strip
//! shows what is [`left`](AssignLayout::left).

use std::collections::HashMap;

use card_dsl::dsl::HarmKind;
use game_core::action::{AssignedShare, InputResponse};
use game_core::engine::{ChoiceOption, HarmAmount, InputKind, OptionId};
use leptos::prelude::*;
use protocol::{CampaignId, LogPosition};

use crate::badge::{self, Badge, BadgeKind, SlotHovers};
use crate::store::{ClientState, Store};

/// The options of the assign prompt this account answers, else empty: one per
/// card that can take some of the deal. Pure.
///
/// They never appear among
/// [`pending_options`](crate::interaction::pending_options), so they open no
/// context menu and light no card or tab: the steppers are where a player acts
/// on them.
#[must_use]
pub fn assign_options(state: &ClientState) -> Vec<ChoiceOption> {
    state
        .answerable_request()
        .filter(|request| matches!(request.kind, InputKind::Assign(_)))
        .map(|request| request.options)
        .unwrap_or_default()
}

/// The assign prompt this account answers, and where in the log it stands.
#[derive(Debug, Clone, PartialEq)]
struct LivePrompt {
    campaign: Option<CampaignId>,
    at: LogPosition,
    asked: HarmAmount,
    options: Vec<ChoiceOption>,
}

impl LivePrompt {
    fn of(state: &ClientState) -> Option<Self> {
        let request = state.answerable_request()?;
        let InputKind::Assign(asked) = request.kind else {
            return None;
        };
        Some(Self {
            campaign: state.campaign_id.clone(),
            at: state.prompt,
            asked,
            options: request.options,
        })
    }
}

/// What each option is given. An option given nothing may be absent.
type Shares = HashMap<OptionId, HarmAmount>;

/// The layout in progress, shared by the cards' steppers and the prompt strip.
///
/// It belongs to the prompt it was made for, so a prompt that replaces that one
/// starts empty. A refused answer replaces no prompt, so the layout stays.
#[derive(Clone, Copy)]
pub struct AssignLayout {
    live: Memo<Option<LivePrompt>>,
    made: RwSignal<Option<(LivePrompt, Shares)>>,
}

impl AssignLayout {
    /// The layout for the prompts `store` holds, nothing assigned.
    #[must_use]
    pub fn new(store: Store) -> Self {
        Self {
            live: Memo::new(move |_| store.with(LivePrompt::of)),
            made: RwSignal::new(None),
        }
    }

    /// Read the live prompt and the shares made for it, none while no assign
    /// prompt is live. Reactive.
    fn read<U>(self, f: impl FnOnce(&LivePrompt, &Shares) -> U) -> Option<U> {
        self.live.with(|live| {
            let live = live.as_ref()?;
            self.made.with(|made| {
                let made = made.as_ref().filter(|(prompt, _)| prompt == live);
                Some(match made {
                    Some((_, shares)) => f(live, shares),
                    None => f(live, &Shares::new()),
                })
            })
        })
    }

    /// What `option` is given. Reactive.
    #[must_use]
    pub fn share(self, option: OptionId) -> HarmAmount {
        self.read(|_, shares| shares.get(&option).copied())
            .flatten()
            .unwrap_or_default()
    }

    /// What is still to assign. Reactive.
    #[must_use]
    pub fn left(self) -> HarmAmount {
        self.read(|live, shares| {
            let mut left = live.asked;
            for kind in HarmKind::ALL {
                for share in shares.values() {
                    *left.of_mut(kind) -= share.of(kind);
                }
            }
            left
        })
        .unwrap_or_default()
    }

    /// Whether `option` can take one more of `kind`. Reactive.
    #[must_use]
    pub fn can_take(self, option: &ChoiceOption, kind: HarmKind) -> bool {
        let limit = option.limit.unwrap_or_default();
        self.left().of(kind) > 0 && self.share(option.id).of(kind) < limit.of(kind)
    }

    /// Whether there is any of `kind` to take back from `option`. Reactive.
    #[must_use]
    pub fn can_give_back(self, option: &ChoiceOption, kind: HarmKind) -> bool {
        self.share(option.id).of(kind) > 0
    }

    /// Give `option` one more of `kind`, if it can take it.
    fn assign_one(self, option: &ChoiceOption, kind: HarmKind) {
        if untrack(|| self.can_take(option, kind)) {
            self.change(option.id, |share| *share.of_mut(kind) += 1);
        }
    }

    /// Take one of `kind` back from `option`, if it was given any.
    fn take_one_back(self, option: &ChoiceOption, kind: HarmKind) {
        if untrack(|| self.can_give_back(option, kind)) {
            self.change(option.id, |share| *share.of_mut(kind) -= 1);
        }
    }

    fn change(self, option: OptionId, change: impl FnOnce(&mut HarmAmount)) {
        let current = untrack(|| self.read(|live, shares| (live.clone(), shares.clone())));
        if let Some((live, mut shares)) = current {
            change(shares.entry(option).or_default());
            self.made.set(Some((live, shares)));
        }
    }

    /// The answer the layout makes: each option given any, in the order the
    /// prompt offers them. Not reactive.
    #[must_use]
    pub fn answer(self) -> InputResponse {
        let shares = untrack(|| {
            self.read(|live, shares| {
                let given = live.options.iter().filter_map(|option| {
                    let amount = *shares.get(&option.id)?;
                    (!amount.is_zero()).then_some(AssignedShare {
                        option: option.id,
                        amount,
                    })
                });
                given.collect()
            })
        });
        InputResponse::Assign {
            shares: shares.unwrap_or_default(),
        }
    }
}

/// One card's damage or horror token with a `+` above it and a `−` below, or
/// either side of it on an exhausted card or a failed image (`style.css`).
///
/// The token is the `badge` the layout makes of it, or a faded 0. The `+` gives
/// `option` a point and is disabled while it can take no more; the `−` takes
/// one back, and is hidden while there is none. The buttons hang off the token,
/// which keeps its place. `hovers` are the card's: its popover is closed while
/// the pointer is on the token or a button, and the token opens its own.
pub(crate) fn stepper(
    layout: AssignLayout,
    option: ChoiceOption,
    kind: HarmKind,
    badge: impl Fn() -> Option<Badge> + Send + 'static,
    hovers: SlotHovers,
) -> impl IntoView {
    let counts = BadgeKind::from(kind);
    let noun = counts.noun();
    let assign = format!("Assign 1 {noun} to {}", option.label);
    let take_back = format!("Take 1 {noun} back");
    let option = StoredValue::new(option);
    let full = move || !option.with_value(|option| layout.can_take(option, kind));
    let untouched = move || !option.with_value(|option| layout.can_give_back(option, kind));
    let token = move || {
        let badge = badge().unwrap_or_else(|| Badge::nothing_yet(counts));
        badge::badge_view(&badge, Some(hovers))
    };
    view! {
        <div class=counts.corner().class()>
            <div class="stepper" {..hovers.card().closed_over()}>
                <button
                    class="step step--plus"
                    title=assign.clone()
                    aria-label=assign
                    disabled=full
                    on:click=move |_| option.with_value(|option| layout.assign_one(option, kind))
                >
                    "+"
                </button>
                {token}
                <button
                    class="step step--minus"
                    title=take_back.clone()
                    aria-label=take_back
                    disabled=untouched
                    on:click=move |_| option.with_value(|option| layout.take_one_back(option, kind))
                >
                    "−"
                </button>
            </div>
        </div>
    }
}
