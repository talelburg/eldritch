use super::*;

#[test]
fn a_restart_close_waits_as_restarting() {
    for current in [ConnStatus::Connected, ConnStatus::Reconnecting] {
        assert_eq!(
            current.retrying_after(SocketEnding::Restarting),
            ConnStatus::Restarting,
            "from {current:?}"
        );
    }
}

#[test]
fn a_drop_while_restarting_stays_restarting() {
    // While the server is down its connects are refused, which the browser
    // reports as 1006: a disconnect, which mustn't flicker the banner to
    // "Reconnecting…".
    assert_eq!(
        ConnStatus::Restarting.retrying_after(SocketEnding::Disconnected),
        ConnStatus::Restarting
    );
}

#[test]
fn a_drop_otherwise_waits_as_reconnecting() {
    for current in [
        ConnStatus::Connecting,
        ConnStatus::Connected,
        ConnStatus::Reconnecting,
        ConnStatus::Home,
        ConnStatus::InLobby,
    ] {
        assert_eq!(
            current.retrying_after(SocketEnding::Disconnected),
            ConnStatus::Reconnecting,
            "from {current:?}"
        );
    }
}
