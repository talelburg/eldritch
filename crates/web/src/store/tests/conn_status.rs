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
    ] {
        assert_eq!(
            current.retrying_after(SocketEnding::Disconnected),
            ConnStatus::Reconnecting,
            "from {current:?}"
        );
    }
}

#[test]
fn a_connection_that_failed_for_good_says_to_reload_everywhere_but_home() {
    for screen in [Screen::Lobby, Screen::Board] {
        let state = ClientState {
            screen,
            status: ConnStatus::Failed,
            ..ClientState::default()
        };
        assert_eq!(
            state.lock_banner(),
            Some("Connection failed. Reload to try again."),
            "on {screen:?}"
        );
    }
    let home = ClientState {
        screen: Screen::Home,
        status: ConnStatus::Failed,
        ..ClientState::default()
    };
    assert_eq!(
        home.lock_banner(),
        None,
        "home is played over no connection"
    );
}

#[test]
fn a_screen_takes_input_only_while_it_is_up() {
    for screen in [Screen::Home, Screen::Lobby] {
        let state = ClientState {
            screen,
            status: ConnStatus::Connected,
            ..ClientState::default()
        };
        assert!(state.locks(Screen::Board), "the board behind {screen:?}");
    }
}
