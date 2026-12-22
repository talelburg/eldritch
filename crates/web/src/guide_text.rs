//! A campaign guide's text as the introductions' overlays show it.

use game_core::scenario::{GuideLine, Passage};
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
fn lines_view(passage: Passage) -> impl IntoView {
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

/// Whether `line` is an item of a list.
fn is_listed(line: &GuideLine) -> bool {
    match line {
        GuideLine::Bullet(_) | GuideLine::Step(_) | GuideLine::SubBullet(_) => true,
        GuideLine::Heading(_) | GuideLine::Paragraph(_) => false,
    }
}

/// One line of the guide, its symbol tokens drawn as glyphs.
fn line_view(line: GuideLine) -> AnyView {
    let markup = card::render_markup;
    match line {
        GuideLine::Heading(text) => view! { <h2>{markup(text)}</h2> }.into_any(),
        GuideLine::Paragraph(text) => view! { <p>{markup(text)}</p> }.into_any(),
        GuideLine::Bullet(text) => view! { <li>{markup(text)}</li> }.into_any(),
        GuideLine::Step(text) => view! { <li class="guide-step">{markup(text)}</li> }.into_any(),
        GuideLine::SubBullet(text) => {
            view! { <li class="sub-bullet">{markup(text)}</li> }.into_any()
        }
    }
}
