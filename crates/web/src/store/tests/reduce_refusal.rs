use super::*;

#[test]
fn a_not_yours_refusal_shows_a_generic_error() {
    let mut s = ClientState::default();
    reduce(&mut s, ServerMessage::Rejected(Refusal::NotYours));
    assert_eq!(
        s.last_rejection.as_deref(),
        Some("Something went wrong. Reload if it keeps happening.")
    );
}

#[test]
fn an_engine_refusal_shows_its_reason_without_touching_game() {
    let mut s = ClientState {
        game: Some(sample_state()),
        outcome: Some(EngineOutcome::Done),
        ..Default::default()
    };
    let before = s.game.clone();
    reduce(
        &mut s,
        ServerMessage::Rejected(Refusal::Engine("not your turn".into())),
    );
    assert_eq!(s.last_rejection.as_deref(), Some("not your turn"));
    assert_eq!(s.game, before);
    assert_eq!(s.outcome, Some(EngineOutcome::Done));
}

#[test]
fn a_stale_prompt_refusal_pushes_nothing() {
    let mut s = ClientState::default();
    reduce(
        &mut s,
        hello_at(4, vec![LogBatch::start(vec![Event::ScenarioStarted])]),
    );
    let before = s.clone();

    reduce(&mut s, ServerMessage::Rejected(Refusal::StalePrompt));

    assert_eq!(s, before, "the newer state is already on its way");
}

#[test]
fn a_failed_refusal_shows_a_save_error() {
    let mut s = ClientState::default();
    reduce(&mut s, ServerMessage::Rejected(Refusal::Failed));
    assert_eq!(
        s.last_rejection.as_deref(),
        Some("Couldn't save, try again.")
    );
}

#[test]
fn an_unrecordable_refusal_shows_a_generic_error_not_a_retry() {
    let mut s = ClientState::default();
    reduce(&mut s, ServerMessage::Rejected(Refusal::Unrecordable));
    assert_eq!(
        s.last_rejection.as_deref(),
        Some("Something went wrong. Reload if it keeps happening.")
    );
}

#[test]
fn a_panicked_refusal_shows_a_generic_error_not_a_retry() {
    let mut s = ClientState::default();
    reduce(&mut s, ServerMessage::Rejected(Refusal::Panicked));
    assert_eq!(
        s.last_rejection.as_deref(),
        Some("Something went wrong. Reload if it keeps happening.")
    );
}

#[test]
fn a_failed_lobby_refusal_shows_a_save_error() {
    let mut s = ClientState::default();
    reduce(
        &mut s,
        ServerMessage::LobbyRefused {
            reason: LobbyRefusal::Failed,
        },
    );
    assert_eq!(s.toast.as_deref(), Some("Couldn't save, try again."));
}

#[test]
fn a_malformed_refusal_shows_a_generic_error() {
    let mut s = ClientState::default();
    reduce(&mut s, ServerMessage::Rejected(Refusal::Malformed));
    assert_eq!(
        s.last_rejection.as_deref(),
        Some("Something went wrong. Reload if it keeps happening.")
    );
}

#[test]
fn a_lobby_command_after_begin_campaign_says_the_investigators_cant_change() {
    let mut s = ClientState::default();
    reduce(
        &mut s,
        ServerMessage::LobbyRefused {
            reason: LobbyRefusal::Begun,
        },
    );
    assert_eq!(
        s.toast.as_deref(),
        Some("The campaign has begun, so its investigators can't change.")
    );
}

#[test]
fn a_begin_the_weakness_pool_is_too_small_for_says_how_many_it_has() {
    let mut s = ClientState::default();
    reduce(
        &mut s,
        ServerMessage::LobbyRefused {
            reason: LobbyRefusal::WeaknessPoolShortfall(PoolShortfall {
                needed: 2,
                available: 1,
            }),
        },
    );
    assert_eq!(
        s.toast.as_deref(),
        Some("The weakness pool has too few cards: 2 random basic weaknesses needed, 1 left.")
    );
}

#[test]
fn a_campaign_page_refusal_shows_its_reason_as_a_toast() {
    let mut s = ClientState::default();
    reduce(
        &mut s,
        ServerMessage::CampaignPageRefused {
            reason: CampaignPageRefusal::Seating("the weakness pool is empty".into()),
        },
    );
    assert_eq!(
        s.toast.as_deref(),
        Some("The game couldn't start: the weakness pool is empty")
    );
    reduce(
        &mut s,
        ServerMessage::CampaignPageRefused {
            reason: CampaignPageRefusal::Failed,
        },
    );
    assert_eq!(s.toast.as_deref(), Some("Couldn't save, try again."));
}
