//! What a view sends through: the [`Sender`] its page provides in context.
//!
//! The wasm build's transport provides one that feeds the socket, and a test's
//! records what was sent.

use leptos::prelude::*;
use protocol::ClientMessage;

/// What sending a message to the server does with it, provided through context.
#[derive(Clone, Copy)]
pub struct Sender(pub Callback<ClientMessage>);

/// Send `message` through the [`Sender`] in context. A render-only mount
/// provides none, and then nothing is sent.
pub fn send(message: ClientMessage) {
    if let Some(Sender(send)) = use_context::<Sender>() {
        send.run(message);
    }
}
