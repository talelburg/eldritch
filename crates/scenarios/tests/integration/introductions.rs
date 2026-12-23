//! Each campaign's introduction, and each scenario's introduction and Setup,
//! against the vendored campaign guide, line for line and kind for kind.
//!
//! The words a page leaves out, by the rule on [`GuideLine`], are listed in its
//! test.
//!
//! What a module carries is the guide's page from its title to the end of Setup,
//! and what a campaign carries is everything the guide prints before its first
//! scenario but how to keep the Campaign Log.

use std::fs;
use std::path::Path;

use game_core::scenario::{GuideLine, ScenarioId};
use game_core::state::CampaignLog;
use scenarios::{night_of_the_zealot, the_gathering};

/// The lines of the Night of the Zealot page `file` before its section headed
/// `section`, in the printed order, without the transcriber's notes, which
/// aren't the guide's words. Each of `left_out` is cut from the page once, and
/// must be on it.
fn printed_before(section: &str, file: &str, left_out: &[&str]) -> Vec<GuideLine> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/campaign-guides/night-of-the-zealot")
        .join(file);
    let page = fs::read_to_string(path).expect("the guide is vendored");
    let (before, _) = page
        .split_once(&format!("\n## {section}\n"))
        .expect("the page has the section");
    let mut shown = before.to_owned();
    for words in left_out {
        assert!(shown.contains(words), "{file} doesn't print {words:?}");
        shown = shown.replacen(words, "", 1);
    }
    let shown: &'static str = shown.leak();
    shown
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with("> *[Transcriber: "))
        .map(printed_line)
        .collect()
}

/// `line` of a guide's markdown, as the kind its marker makes it. A step's
/// number is in bold where the guide prints it so.
fn printed_line(line: &'static str) -> GuideLine {
    if let Some(text) = line.strip_prefix("  - ") {
        GuideLine::SubBullet(text)
    } else if let Some(text) = line.strip_prefix("- ") {
        GuideLine::Bullet(text)
    } else if line.starts_with('#') {
        GuideLine::Heading(line.trim_start_matches('#').trim_start())
    } else if line
        .trim_start_matches('*')
        .starts_with(|first: char| first.is_ascii_digit())
    {
        GuideLine::Step(line)
    } else {
        GuideLine::Paragraph(line)
    }
}

/// The guide prints no directive on this page, so it is one passage, and
/// nothing on it depends on the campaign log.
#[test]
fn the_gatherings_introduction_is_the_guides_page_in_one_passage() {
    let printed = printed_before(
        "DO NOT READ",
        "the_gathering.md",
        &[" These sets are indicated by the following icons:"],
    );
    assert_eq!(printed.len(), 7, "a title, a paragraph, Setup, 4 bullets");
    let module = scenarios::module_for(&ScenarioId::new(the_gathering::ID)).expect("it is built");

    assert_eq!(
        (module.introduction)(&CampaignLog::default()),
        [&printed[..]]
    );
}

/// The page's first line is the guide's own title, above the introduction.
#[test]
fn night_of_the_zealots_introduction_is_the_guides_two_sections_in_one_passage() {
    let printed = printed_before("The Campaign Log", "campaign_setup.md", &[]);
    let [GuideLine::Heading("Campaign Guide — NIGHT OF THE ZEALOT"), introduction @ ..] =
        &printed[..]
    else {
        panic!(
            "the page opens with the guide's title: {:?}",
            printed.first()
        );
    };
    assert_eq!(
        introduction.len(),
        17,
        "a heading, 5 paragraphs, a heading, a paragraph, 4 steps, 4 bags, a paragraph"
    );

    assert_eq!(
        night_of_the_zealot::CAMPAIGN.introduction,
        Some(introduction)
    );
}
