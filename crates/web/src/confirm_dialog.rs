//! The confirmation a destructive command asks before it is given: a dialog
//! over a scrim, with the button that goes ahead and Cancel.

use leptos::prelude::*;

/// A confirmation asking what its `children` say. Either button calls `close`,
/// and the one labelled `confirm`, of class `confirm_class`, then calls
/// `on_confirm`.
#[component]
pub(crate) fn ConfirmDialog(
    /// The label of the button that goes ahead.
    confirm: &'static str,
    /// That button's class.
    confirm_class: &'static str,
    /// Close the dialog.
    #[prop(into)]
    close: Callback<()>,
    /// Go ahead.
    #[prop(into)]
    on_confirm: Callback<()>,
    /// The question, and what else it says.
    children: Children,
) -> impl IntoView {
    view! {
        <div class="dialog-backdrop"></div>
        <div class="confirm-dialog" role="dialog" aria-modal="true">
            {children()}
            <button
                class=confirm_class
                on:click=move |_| {
                    close.run(());
                    on_confirm.run(());
                }
            >
                {confirm}
            </button>
            <button class="confirm-cancel" on:click=move |_| close.run(())>
                "Cancel"
            </button>
        </div>
    }
}
