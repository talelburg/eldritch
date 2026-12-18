//! Board interactivity routing: map an `AwaitingInput`'s options to the
//! board entity each acts on (via `OptionTarget`), plus the `ContextMenu`
//! that renders a chosen entity's options.
//!
//! The routing fns are pure and native-tested; `ContextMenu` is wasm-only (it
//! submits through the wasm-only `controls::submit`).

use std::collections::BTreeSet;

use card_dsl::card_data::CardCode;
#[cfg(target_arch = "wasm32")]
use game_core::action::InputResponse;
use game_core::engine::{ChoiceOption, EngineOutcome, InputKind, OptionTarget};
use game_core::state::InvestigatorId;
#[cfg(not(target_arch = "wasm32"))]
use leptos::prelude::GetUntracked as _;
#[cfg(target_arch = "wasm32")]
use leptos::prelude::*;
use leptos::prelude::{use_context, RwSignal, Signal};
#[cfg(target_arch = "wasm32")]
use web_sys::MouseEvent;

#[cfg(target_arch = "wasm32")]
use crate::card;
#[cfg(target_arch = "wasm32")]
use crate::controls;
#[cfg(target_arch = "wasm32")]
use crate::decision;
#[cfg(target_arch = "wasm32")]
use crate::store;
use crate::store::ClientState;

/// The live prompt's options this account may pick. Pure.
///
/// They are the [`answerable_request`](ClientState::answerable_request)'s
/// `options`, else empty: `Done`, `Rejected`, no outcome, or a prompt this
/// account doesn't answer. Empty too for an assign prompt, whose options are
/// not picked but given a share
/// ([`assign_options`](crate::assign_layout::assign_options)).
#[must_use]
pub fn pending_options(state: &ClientState) -> Vec<ChoiceOption> {
    state
        .answerable_request()
        .filter(|request| !matches!(request.kind, InputKind::Assign(_)))
        .map(|request| request.options)
        .unwrap_or_default()
}

/// The options anchored to `target`, in offered order. Pure; a linear scan
/// (option counts are tiny, so `OptionTarget` needs no `Hash`).
#[must_use]
pub fn options_for(options: &[ChoiceOption], target: &OptionTarget) -> Vec<ChoiceOption> {
    options
        .iter()
        .filter(|o| o.target.as_ref() == Some(target))
        .cloned()
        .collect()
}

/// The board surface the **live prompt itself** renders on, else `None` — either
/// because no prompt is live or because the prompt is un-anchored (ADR 0011).
///
/// Read by the prompt strips, which suppress the open-turn menu's *text* when
/// this is a [`TurnControl`](OptionTarget::TurnControl) — structurally, rather
/// than by matching the `"Choose an action"` string. The option-less counterpart
/// the encounter deck reads is [`confirm_anchor`]. Pure.
#[must_use]
pub fn prompt_anchor(state: &ClientState) -> Option<OptionTarget> {
    match &state.outcome {
        Some(EngineOutcome::AwaitingInput { request, .. }) => request.target.clone(),
        _ => None,
    }
}

/// The anchor of a live **option-less** prompt — a
/// [`Confirm`](InputKind::Confirm) — this account answers, else `None`.
///
/// The request anchor is read only for option-less prompts (ADR 0011): a
/// `PickSingle`/`PickMultiple` routes per-option. This is what tells the Mythos
/// encounter draw from the skill-test acknowledge pause, which are the same shape
/// on the wire but for this field. Pure.
#[must_use]
pub fn confirm_anchor(state: &ClientState) -> Option<OptionTarget> {
    state
        .answerable_request()
        .filter(|request| request.kind == InputKind::Confirm)
        .and_then(|request| request.target)
}

/// Context newtype carrying [`confirm_anchor`] as a signal, so a board surface
/// (the encounter deck) reads it without prop-drilling — the option-less mirror
/// of [`PendingOptions`].
#[derive(Clone)]
pub struct ConfirmAnchor(pub Signal<Option<OptionTarget>>);

/// The options actionable for a specific hand card.
///
/// Those are the options anchored to its exact slot
/// (`HandCard { investigator, hand_index }`, the Play menu) or to its code
/// (`HandCardByCode { investigator, code }`, a Fast reaction event — every
/// copy). Pure.
#[must_use]
pub fn options_for_hand_card(
    options: &[ChoiceOption],
    investigator: InvestigatorId,
    index: u8,
    code: &CardCode,
) -> Vec<ChoiceOption> {
    options
        .iter()
        .filter(|o| match &o.target {
            Some(OptionTarget::HandCard {
                investigator: i,
                hand_index,
            }) => *i == investigator && *hand_index == index,
            Some(OptionTarget::HandCardByCode {
                investigator: i,
                code: c,
            }) => *i == investigator && c == code,
            _ => false,
        })
        .cloned()
        .collect()
}

/// The labels a board context menu shows for `options`, in order. Pure.
///
/// A menu whose entries name more than one investigator suffixes each named
/// entry with its investigator's name from `name_of` ("Advance act — Roland
/// Banks"), so a player holding two seats can tell which one an entry answers
/// as. A menu whose entries all name one investigator, or none, keeps its
/// labels.
#[must_use]
pub fn menu_labels(
    options: &[ChoiceOption],
    name_of: impl Fn(InvestigatorId) -> String,
) -> Vec<String> {
    let named: BTreeSet<InvestigatorId> = options.iter().filter_map(|o| o.investigator).collect();
    options
        .iter()
        .map(|o| match o.investigator {
            Some(investigator) if named.len() > 1 => {
                format!("{} — {}", o.label, name_of(investigator))
            }
            _ => o.label.clone(),
        })
        .collect()
}

/// Context newtype carrying the derived pending-options signal, so any entity
/// reads it without prop-drilling. A distinct type so it can't collide with
/// other `Signal` contexts.
#[derive(Clone)]
pub struct PendingOptions(pub Signal<Vec<ChoiceOption>>);

/// The live prompt's options, read from [`PendingOptions`] **untracked**, as
/// they stand at mount; empty when no board context is provided.
///
/// That one-off read is right for a board component body, and calling this is how
/// one reads the options. A board component is rebuilt from scratch whenever
/// the options change: the map and the header are reactive closures over the
/// store, and the dock panel rebuilds whenever what it shows changes, the
/// options included (the board's `PanelShown`). So they can't change without
/// that rebuild, and a tracked read there would subscribe nothing: it would
/// only log Leptos's "outside a reactive tracking context" warning on every
/// mount. A caller not rebuilt by such a parent must read the signal tracked
/// instead.
#[must_use]
pub fn pending_options_untracked() -> Vec<ChoiceOption> {
    use_context::<PendingOptions>()
        .map(|p| p.0.get_untracked())
        .unwrap_or_default()
}

/// Multi-select (`PickMultiple`) UI state, shared so hand cards toggle it and the
/// prompt strip reads it. `active` is true iff a `PickMultiple` prompt is live.
#[derive(Clone)]
pub struct MultiSelect {
    /// True iff the live outcome is `AwaitingInput { kind: PickMultiple }`.
    pub active: Signal<bool>,
    /// The ids of the chosen options, each anchored to a hand card the request
    /// offers.
    pub selected: RwSignal<BTreeSet<u32>>,
}

/// True iff the live outcome is an `AwaitingInput` whose kind is `PickMultiple`
/// (mulligan / skill-test commit / hand-size discard), and this account
/// answers it. Pure.
#[must_use]
pub fn is_multi_select(state: &ClientState) -> bool {
    state
        .answerable_request()
        .is_some_and(|request| matches!(request.kind, InputKind::PickMultiple(_)))
}

/// A popover of a board entity's offered options. When `open` is
/// `Some((x, y))`, renders a full-screen transparent `.menu-backdrop` (click →
/// close) and a `.context-menu` positioned `fixed` at viewport coords `(x, y)`
/// (so it escapes any `overflow`/positioning ancestor); a click submits
/// `ResolveInput(PickSingle(id))` and closes. wasm-only — submits through the
/// wasm-only `controls::submit`.
#[cfg(target_arch = "wasm32")]
#[leptos::component]
pub fn ContextMenu(
    options: Vec<ChoiceOption>,
    open: RwSignal<Option<(i32, i32)>>,
) -> impl IntoView {
    let store = store::use_store();
    let labels = menu_labels(&options, |id| {
        store.with_untracked(|s| s.investigator_name(id))
    });
    view! {
        {move || {
            let Some((x, y)) = open.get() else {
                return ().into_any();
            };
            let buttons: Vec<_> = options
                .iter()
                .zip(labels.iter().cloned())
                .map(|(opt, label)| {
                    let id = opt.id;
                    view! {
                        <button
                            class="menu-item"
                            on:click=move |ev| {
                                ev.stop_propagation();
                                controls::submit(InputResponse::PickSingle(id));
                                open.set(None);
                            }
                        >
                            {card::render_markup(&label)}
                        </button>
                    }
                })
                .collect();
            let style = format!("left:{x}px;top:{y}px;");
            view! {
                <div
                    class="menu-backdrop"
                    on:click=move |ev| {
                        ev.stop_propagation();
                        open.set(None);
                    }
                ></div>
                <div class="context-menu" style=style>{buttons}</div>
            }
            .into_any()
        }}
    }
}

/// The interactive trigger for a board entity's context menu, wasm-only.
///
/// A transparent hit-layer covering the anchor captures the open click's viewport
/// coords into `open`; the [`ContextMenu`] renders there. Embedded by each entity
/// under `#[cfg(target_arch = "wasm32")]` so no `web_sys` touches the host build;
/// the anchor supplies the `actionable` glow class + `position: relative`.
///
/// **Renders nothing while a decision modal is up**. That modal is the
/// sole surface for the choice it carries, and the rule belongs here rather than
/// at each of the eight entities that embed a menu: an entity decides whether it
/// has options, not whether a menu is how they are offered. The glow is
/// untouched — it stays on the anchor, and on the card the choice is printed on
/// it is the provenance signal saying where the choice came from.
#[cfg(target_arch = "wasm32")]
pub fn menu_layer(options: Vec<ChoiceOption>, open: RwSignal<Option<(i32, i32)>>) -> impl IntoView {
    if decision::menus_are_suppressed() {
        return ().into_any();
    }
    view! {
        <div
            class="menu-hit"
            on:click=move |ev: MouseEvent| {
                ev.stop_propagation();
                open.set(Some((ev.client_x(), ev.client_y())));
            }
        ></div>
        <ContextMenu options=options open=open/>
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use game_core::engine::OptionId;
    use game_core::state::{EnemyId, LocationId};
    use game_core::test_support;

    use super::*;

    fn opt(id: u32, target: OptionTarget) -> ChoiceOption {
        ChoiceOption::new(OptionId(id), format!("opt{id}")).at(target)
    }

    /// An un-anchored option — the `None` spelling that replaced
    /// `OptionTarget::Global` (ADR 0011).
    fn loose(id: u32) -> ChoiceOption {
        ChoiceOption::new(OptionId(id), format!("opt{id}"))
    }

    #[test]
    fn pending_options_empty_when_not_awaiting() {
        assert!(pending_options(&ClientState::default()).is_empty());
    }

    #[test]
    fn pending_options_returns_the_awaiting_requests_options() {
        let state = ClientState {
            outcome: Some(test_support::awaiting_pick_single_with(
                "x",
                vec![opt(0, OptionTarget::Location(LocationId(10)))],
            )),
            ..Default::default()
        }
        .you_hold_every_investigator();
        assert_eq!(pending_options(&state).len(), 1);
    }

    #[test]
    fn options_for_returns_only_the_matching_anchor() {
        let opts = vec![
            opt(0, OptionTarget::Location(LocationId(10))),
            opt(1, OptionTarget::Enemy(EnemyId(7))),
            loose(2),
            opt(3, OptionTarget::Location(LocationId(11))),
        ];
        let got = options_for(&opts, &OptionTarget::Location(LocationId(10)));
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].id, OptionId(0));
    }

    #[test]
    fn options_route_to_the_four_new_anchors() {
        let inv = InvestigatorId(1);
        let opts = vec![
            opt(0, OptionTarget::TurnControl(inv)),
            opt(1, OptionTarget::ResourcePool(inv)),
            opt(2, OptionTarget::PlayerDeck(inv)),
            opt(3, OptionTarget::EncounterDeck),
            opt(4, OptionTarget::PlayerDeck(InvestigatorId(2))),
        ];
        let ids = |t| -> Vec<u32> { options_for(&opts, &t).iter().map(|o| o.id.0).collect() };
        assert_eq!(ids(OptionTarget::TurnControl(inv)), vec![0]);
        assert_eq!(ids(OptionTarget::ResourcePool(inv)), vec![1]);
        assert_eq!(
            ids(OptionTarget::PlayerDeck(inv)),
            vec![2],
            "one investigator's deck does not pick up another's Draw"
        );
        assert_eq!(ids(OptionTarget::EncounterDeck), vec![3]);
    }

    #[test]
    fn prompt_anchor_reads_the_request_not_the_options() {
        assert_eq!(prompt_anchor(&ClientState::default()), None);

        let mut state = ClientState {
            outcome: Some(test_support::awaiting_pick_single_with("x", vec![loose(0)])),
            ..Default::default()
        };
        assert_eq!(prompt_anchor(&state), None, "un-anchored request");

        if let Some(EngineOutcome::AwaitingInput { request, .. }) = &mut state.outcome {
            request.target = Some(OptionTarget::TurnControl(InvestigatorId(1)));
        }
        assert_eq!(
            prompt_anchor(&state),
            Some(OptionTarget::TurnControl(InvestigatorId(1)))
        );
    }

    #[test]
    fn confirm_anchor_tells_the_two_confirms_apart() {
        // The Mythos draw and the skill-test acknowledge are both option-less
        // `Confirm`s; only the request anchor separates them (ADR 0011).
        let mut ack = ClientState {
            outcome: Some(test_support::awaiting_confirm_input(
                "Acknowledge the skill-test result.",
            )),
            ..Default::default()
        }
        .you_hold_every_investigator();
        assert_eq!(
            confirm_anchor(&ack),
            None,
            "the acknowledge pause is un-anchored"
        );

        if let Some(EngineOutcome::AwaitingInput { request, .. }) = &mut ack.outcome {
            request.target = Some(OptionTarget::EncounterDeck);
        }
        assert_eq!(confirm_anchor(&ack), Some(OptionTarget::EncounterDeck));

        // A PickSingle anchored there is not option-less, so its anchor is not
        // read at the request level — the Draw button stays dark.
        let pick = ClientState {
            outcome: Some(test_support::awaiting_pick_single_with(
                "x",
                vec![opt(0, OptionTarget::EncounterDeck)],
            )),
            ..Default::default()
        }
        .you_hold_every_investigator();
        assert_eq!(confirm_anchor(&pick), None);
    }

    #[test]
    fn is_multi_select_true_only_for_pick_multiple() {
        let mut state = ClientState {
            outcome: Some(test_support::awaiting_commit_input("Commit", &[0])),
            ..Default::default()
        }
        .you_hold_every_investigator();
        state.outcome = None;
        assert!(!is_multi_select(&state)); // no outcome

        state.outcome = Some(EngineOutcome::Done);
        assert!(!is_multi_select(&state));

        state.outcome = Some(test_support::awaiting_commit_input("Commit", &[0]));
        assert!(is_multi_select(&state));

        state.outcome = Some(test_support::awaiting_pick_single_with("x", vec![loose(0)]));
        assert!(!is_multi_select(&state));
    }

    #[test]
    fn options_for_hand_card_matches_index_and_code() {
        let inv = InvestigatorId(1);
        let code = CardCode::new("01022");
        let opts = vec![
            ChoiceOption::new(OptionId(0), "Play").at(OptionTarget::HandCard {
                investigator: inv,
                hand_index: 0,
            }),
            ChoiceOption::new(OptionId(1), "Trigger").at(OptionTarget::HandCardByCode {
                investigator: inv,
                code: code.clone(),
            }),
            ChoiceOption::new(OptionId(2), "Other").at(OptionTarget::HandCard {
                investigator: inv,
                hand_index: 5,
            }),
            ChoiceOption::new(OptionId(3), "OtherCode").at(OptionTarget::HandCardByCode {
                investigator: inv,
                code: CardCode::new("zzz"),
            }),
        ];
        let got = options_for_hand_card(&opts, inv, 0, &code);
        let ids: Vec<u32> = got.iter().map(|o| o.id.0).collect();
        assert_eq!(ids, vec![0, 1]); // exact index 0 + matching code; not index 5 / other code
    }

    /// "Advance act" on the act, offered to `investigator`.
    fn advance_for(id: u32, investigator: InvestigatorId) -> ChoiceOption {
        let mut option = ChoiceOption::new(OptionId(id), "Advance act").at(OptionTarget::Act);
        option.investigator = Some(investigator);
        option
    }

    fn roland_or_daisy(id: InvestigatorId) -> String {
        match id.0 {
            1 => "Roland Banks".to_owned(),
            2 => "Daisy Walker".to_owned(),
            _ => unreachable!("only Roland and Daisy are seated"),
        }
    }

    #[test]
    fn a_menu_naming_two_investigators_suffixes_each_entry_with_its_name() {
        let options = [
            advance_for(0, InvestigatorId(1)),
            advance_for(1, InvestigatorId(2)),
        ];
        assert_eq!(
            menu_labels(&options, roland_or_daisy),
            ["Advance act — Roland Banks", "Advance act — Daisy Walker"]
        );
    }

    #[test]
    fn a_menu_naming_one_investigator_keeps_its_labels() {
        let options = [advance_for(0, InvestigatorId(2))];
        assert_eq!(menu_labels(&options, roland_or_daisy), ["Advance act"]);
    }

    #[test]
    fn a_menu_naming_no_investigator_keeps_its_labels() {
        let options = [loose(0), loose(1)];
        assert_eq!(menu_labels(&options, roland_or_daisy), ["opt0", "opt1"]);
    }
}
