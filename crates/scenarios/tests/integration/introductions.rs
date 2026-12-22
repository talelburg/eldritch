//! Each scenario's introduction and Setup against its vendored campaign guide:
//! what a module carries is the guide's page from its title to the end of Setup,
//! line for line and kind for kind.

use std::fs;
use std::path::Path;

use game_core::scenario::{GuideLine, ScenarioId};
use game_core::state::CampaignLog;
use scenarios::the_gathering;

/// The lines of the Night of the Zealot page `file` before its *DO NOT READ*
/// section, in the printed order, without the transcriber's notes, which aren't
/// the guide's words.
fn printed_before_play(file: &str) -> Vec<GuideLine> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/campaign-guides/night-of-the-zealot")
        .join(file);
    let page: &'static str = fs::read_to_string(path)
        .expect("the guide is vendored")
        .leak();
    let (before_play, _) = page
        .split_once("\n## DO NOT READ\n")
        .expect("the page has a DO NOT READ section");
    before_play
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with("> *[Transcriber: "))
        .map(printed_line)
        .collect()
}

/// `line` of a guide's markdown, as the kind its marker makes it.
fn printed_line(line: &'static str) -> GuideLine {
    if let Some(text) = line.strip_prefix("  - ") {
        GuideLine::SubBullet(text)
    } else if let Some(text) = line.strip_prefix("- ") {
        GuideLine::Bullet(text)
    } else if line.starts_with('#') {
        GuideLine::Heading(line.trim_start_matches('#').trim_start())
    } else {
        GuideLine::Paragraph(line)
    }
}

/// The guide prints no directive on this page, so it is one passage, and
/// nothing on it depends on the campaign log.
#[test]
fn the_gatherings_introduction_is_the_guides_page_in_one_passage() {
    let printed = printed_before_play("the_gathering.md");
    assert_eq!(printed.len(), 7, "a title, a paragraph, Setup, 4 bullets");
    let module = scenarios::module_for(&ScenarioId::new(the_gathering::ID)).expect("it is built");

    assert_eq!(
        (module.introduction)(&CampaignLog::default()),
        [&printed[..]]
    );
}
