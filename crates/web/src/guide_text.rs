//! A campaign guide's text as the introductions' and the resolution's overlays,
//! the campaign log drawer's History and an ended campaign's chronicle show it.

use game_core::scenario::{GuideLine, Passage, ResolutionText};
use leptos::prelude::*;

use crate::card;

/// `passage` in an overlay over the screen, whose box has the `class` beside the
/// one every introduction's has, with `choices`, its buttons, under the text.
pub(crate) fn overlay(
    class: &'static str,
    passage: Passage,
    choices: impl IntoView,
) -> impl IntoView {
    view! {
        <div class="introduction-backdrop"></div>
        <section class=format!("introduction-overlay {class}") role="dialog" aria-modal="true">
            {lines_view(passage)}
            <div class="introduction-choices">{choices}</div>
        </section>
    }
}

/// The lines of `passage`, in order, each run of steps and bullets as one list.
pub(crate) fn lines_view(passage: Passage) -> impl IntoView {
    passage
        .chunk_by(|a, b| is_listed(a) && is_listed(b))
        .map(|run| {
            let lines = run.iter().map(|&line| line_view(line)).collect_view();
            if run.iter().all(is_listed) {
                view! { <ul>{lines}</ul> }.into_any()
            } else {
                lines.into_any()
            }
        })
        .collect_view()
}

/// The story and the instructions of `text`, without its heading.
pub(crate) fn resolution_view(text: &'static ResolutionText) -> impl IntoView {
    let instructions = text
        .instructions
        .iter()
        .map(|line| view! { <li>{text_view(line)}</li> });
    view! {
        {story_view(text)}
        <ul class="resolution-instructions">{instructions.collect_view()}</ul>
    }
}

/// The story of `text` alone.
pub(crate) fn story_view(text: &'static ResolutionText) -> impl IntoView {
    let paragraphs = text
        .story
        .iter()
        .map(|line| view! { <p>{text_view(line)}</p> });
    view! { <div class="resolution-story">{paragraphs.collect_view()}</div> }
}

/// Whether `line` is an item of a list.
fn is_listed(line: &GuideLine) -> bool {
    match line {
        GuideLine::Bullet(_) | GuideLine::Step(_) | GuideLine::SubBullet(_) => true,
        GuideLine::Heading(_) | GuideLine::Paragraph(_) => false,
    }
}

/// One line of the guide.
fn line_view(line: GuideLine) -> AnyView {
    match line {
        GuideLine::Heading(text) => view! { <h2>{text_view(text)}</h2> }.into_any(),
        GuideLine::Paragraph(text) => view! { <p>{text_view(text)}</p> }.into_any(),
        GuideLine::Bullet(text) => view! { <li>{text_view(text)}</li> }.into_any(),
        GuideLine::Step(text) => view! { <li class="guide-step">{text_view(text)}</li> }.into_any(),
        GuideLine::SubBullet(text) => {
            view! { <li class="sub-bullet">{text_view(text)}</li> }.into_any()
        }
    }
}

/// `text`, in the vendored guide's markdown, with its bold and italics set and
/// its symbol tokens drawn as glyphs.
///
/// `**` turns bold on or off and `*` italics, each whatever the other is, so
/// either may hold the other.
pub(crate) fn text_view(text: &str) -> Vec<AnyView> {
    let mut views = Vec::new();
    let mut italic = false;
    for (doubles, run) in text.split("**").enumerate() {
        let bold = doubles % 2 == 1;
        for (singles, piece) in run.split('*').enumerate() {
            if singles > 0 {
                italic = !italic;
            }
            if piece.is_empty() {
                continue;
            }
            let piece = card::render_markup(piece);
            views.push(match (bold, italic) {
                (false, false) => piece.into_any(),
                (false, true) => view! { <em>{piece}</em> }.into_any(),
                (true, false) => view! { <strong>{piece}</strong> }.into_any(),
                (true, true) => view! { <strong><em>{piece}</em></strong> }.into_any(),
            });
        }
    }
    views
}
