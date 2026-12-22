//! Each scenario's resolution texts against its vendored campaign guide, both
//! ways: what a module carries is what the guide prints, and the guide prints no
//! ending a module leaves out.

use std::fs;
use std::path::Path;

use game_core::scenario::{ResolutionId, ScenarioEnding, ScenarioId};
use scenarios::the_gathering;

/// One ending as a guide page prints it.
#[derive(Debug, PartialEq, Eq)]
struct Printed {
    ending: ScenarioEnding,
    heading: String,
    /// The story's paragraphs.
    story: Vec<String>,
    instructions: Vec<String>,
}

/// The endings under the *DO NOT READ* heading of the Night of the Zealot
/// page `file`, in the printed order.
fn printed_endings(file: &str) -> Vec<Printed> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/campaign-guides/night-of-the-zealot")
        .join(file);
    let page = fs::read_to_string(path).expect("the guide is vendored");
    let (_, endings) = page
        .split_once("\n## DO NOT READ\n")
        .expect("the page has a DO NOT READ section");
    let endings = endings.split("\n## ").next().expect("a section");
    endings
        .split("\n### ")
        .skip(1)
        .map(printed_ending)
        .collect()
}

/// `entry`, one ending's heading and everything under it.
fn printed_ending(entry: &str) -> Printed {
    let (heading, body) = entry.split_once('\n').expect("a heading and its text");
    let ending = if let Some(number) = heading.strip_prefix("Resolution ") {
        ScenarioEnding::Resolution(ResolutionId::new(number.parse().expect("a number")))
    } else {
        assert!(
            heading.starts_with("If no resolution was reached"),
            "an unknown ending: {heading}"
        );
        ScenarioEnding::NoResolution
    };
    let blocks = body.lines().filter(|line| !line.is_empty());
    let (instructions, story): (Vec<&str>, Vec<&str>) =
        blocks.partition(|line| line.starts_with("- "));
    Printed {
        ending,
        heading: heading.to_owned(),
        story: story.into_iter().map(str::to_owned).collect(),
        instructions: instructions
            .into_iter()
            .map(|line| line["- ".len()..].to_owned())
            .collect(),
    }
}

#[test]
fn the_gatherings_resolution_texts_are_the_guides() {
    let printed = printed_endings("the_gathering.md");
    assert_eq!(printed.len(), 4, "no resolution, then Resolutions 1 to 3");
    let module = scenarios::module_for(&ScenarioId::new(the_gathering::ID)).expect("it is built");

    let carried: Vec<Printed> = module
        .resolution_texts
        .iter()
        .map(|text| {
            let owned = |lines: &[&str]| lines.iter().map(|&line| line.to_owned()).collect();
            Printed {
                ending: text.ending,
                heading: text.heading.to_owned(),
                story: owned(text.story),
                instructions: owned(text.instructions),
            }
        })
        .collect();

    assert_eq!(carried, printed);
}
