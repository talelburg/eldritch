use super::*;

#[test]
fn a_failed_create_on_your_games_says_so_and_keeps_the_page() {
    let mut state = ClientState {
        status: ConnStatus::Home,
        ..ClientState::default()
    };
    state.create_failed();
    assert_eq!(
        state.toast.as_deref(),
        Some("Couldn't create a game, try again.")
    );
    assert_eq!(state.status, ConnStatus::Home);
}
