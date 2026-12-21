//! A recorder for the native tests of what a control sends, in place of the
//! socket the transport provides.
//!
//! `tests/integration/common/mod.rs` keeps the browser tests' own: an
//! integration test can't reach a `cfg(test)` module.

use std::sync::mpsc;

use leptos::prelude::*;
use protocol::ClientMessage;

use crate::sender::Sender;
use crate::store::{ClientState, Store};

/// Every message `act` sends from a page showing `client`, in order. `act`
/// runs where a view's handlers do: inside an owner with the store and the
/// [`Sender`] in context.
pub(crate) fn sent_by(client: ClientState, act: impl FnOnce(Store)) -> Vec<ClientMessage> {
    let (tx, rx) = mpsc::channel();
    let owner = Owner::new();
    owner.with(|| {
        let signal = RwSignal::new(client);
        provide_context(signal);
        provide_context(Sender(Callback::new(move |message| {
            let _ = tx.send(message);
        })));
        act(signal.into());
    });
    rx.try_iter().collect()
}
