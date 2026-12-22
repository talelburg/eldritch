//! What the client says of a game the server can't resume.
//!
//! Where it stopped and why, the builds, and that it is kept. The "Your
//! campaigns" row, the campaign page's notice and the unresumable-game overlay
//! share it.

use leptos::prelude::*;
use protocol::{ReplayCause, UnresumableCause, UnresumableSummary};

/// Where an unresumable game stopped and why, in plain words: "Stopped at
/// action {n} of {count}: {why}" for a logged answer that no longer
/// replays, and a sentence of its own for a game that stopped before any.
pub(crate) fn stopped(summary: &UnresumableSummary) -> String {
    match &summary.reason {
        UnresumableCause::Replay { seq, cause } => format!(
            "Stopped at action {} of {}: {}",
            seq + 1,
            summary.logged_answers,
            replay_words(cause)
        ),
        UnresumableCause::Fingerprint => "The start or setup now comes out differently".to_owned(),
        UnresumableCause::Start(message) => format!("The game no longer starts: {message}"),
        UnresumableCause::Version => "Stored by an older version of the server".to_owned(),
    }
}

/// Why a logged answer no longer replays, in plain words.
fn replay_words(cause: &ReplayCause) -> String {
    match cause {
        ReplayCause::OptionNotFound { label, matches: 0 } => {
            format!("no option labelled \"{label}\"")
        }
        ReplayCause::OptionNotFound { label, .. } => {
            format!("more than one option labelled \"{label}\"")
        }
        ReplayCause::PromptChanged => "the game now asks something else here".to_owned(),
        ReplayCause::Rejected => "the engine now refuses that answer".to_owned(),
        ReplayCause::Panicked => "this build crashes on that answer".to_owned(),
        ReplayCause::Draws => "the shuffle now comes out differently".to_owned(),
    }
}

/// Where the game stopped and why, the two builds when the game stores the
/// one it started on, and that the game is kept.
#[component]
pub(crate) fn UnresumableDetail(summary: UnresumableSummary) -> impl IntoView {
    let stopped = stopped(&summary);
    let UnresumableSummary {
        created_build,
        server_build,
        ..
    } = summary;
    let builds = created_build.map(|created| {
        format!("It started on build {created}, and the server runs build {server_build}.")
    });
    view! {
        <p class="ur-reason">{stopped}</p>
        {builds.map(|builds| view! { <p class="ur-builds">{builds}</p> })}
        <p class="ur-kept">
            "The game is kept as it was: if the server rolls back to its build, it opens again."
        </p>
    }
}
