//! The campaign page's offer panel: each offer of the last scenario the page
//! asks (GLOSSARY **Offer**), between the top section and the seating.
//!
//! An offer naming an investigator, The Gathering's *"The lead investigator
//! earns the Lita Chantler card and may include it in his or her deck."*,
//! gets Accept and Decline for that investigator's holder. One naming
//! nobody, Resolution 3's *"choose an investigator to earn the Lita Chantler
//! card."*, gets a choice per living investigator of the campaign, and
//! Nobody, for the creator. Every member sees the answer so far, which can
//! change until Start. Each control is offered as
//! [`permission::check`](protocol::permission::check) decides.

use card_dsl::card_data::CardCode;
use game_core::state::InvestigatorFate;
use leptos::prelude::*;
use protocol::campaign_page::CampaignPageView;
use protocol::card_names;
use protocol::offer::{AskedOffer, OfferAnswer};
use protocol::permission::CampaignPageCommand;
use protocol::ClientMessage;

use crate::campaign_page::offer;
use crate::lobby::Offer;
use crate::registry;
use crate::store::{self, ClientState};

/// One offer as the panel shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct OfferRow {
    /// What is offered, to whom.
    text: String,
    /// The answer so far.
    answer: String,
    /// The answers this account may give, each with its label.
    choices: Vec<Choice>,
}

/// An answer a button gives.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Choice {
    /// The offer's position among the result's offers.
    offer: usize,
    /// The button's label.
    label: String,
    /// The answer it sends.
    answer: OfferAnswer,
    /// Whether it is the answer given so far.
    chosen: bool,
    /// Why it is disabled, while it is.
    unavailable: Option<String>,
}

/// The offers the store's campaign page asks, one `.offer` each, with the
/// answers this account may give as buttons. Nothing while it asks none.
#[component]
pub fn OfferPanel() -> impl IntoView {
    let store = store::use_store();
    let cards = registry::use_cards();
    let rows = Memo::new(move |_| {
        store.with(|s| {
            let Some(page) = &s.campaign_page else {
                return Vec::new();
            };
            let name = |code: &CardCode| card_names::card_name(cards, code);
            page.offers
                .iter()
                .map(|asked| row(s, page, asked, &name))
                .collect::<Vec<_>>()
        })
    });

    move || {
        let rows = rows.get();
        (!rows.is_empty()).then(|| {
            view! {
                <section class="offers">
                    {rows
                        .into_iter()
                        .map(|row| {
                            view! {
                                <div class="offer">
                                    <p class="offer-text">{row.text}</p>
                                    <p class="offer-answer">{row.answer}</p>
                                    <div class="offer-choices">
                                        {row.choices.into_iter().map(choice_button).collect_view()}
                                    </div>
                                </div>
                            }
                        })
                        .collect_view()}
                </section>
            }
        })
    }
}

/// The button giving `choice`, pressed while it is the answer so far.
fn choice_button(choice: Choice) -> impl IntoView {
    let Choice {
        offer,
        label,
        answer,
        chosen,
        unavailable,
    } = choice;
    view! {
        <button
            class="offer-choice"
            class:chosen=chosen
            aria-pressed=if chosen { "true" } else { "false" }
            title=unavailable.clone().unwrap_or_default()
            disabled=unavailable.is_some()
            on:click=move |_| {
                crate::sender::send(ClientMessage::AnswerOffer {
                    offer,
                    answer: answer.clone(),
                });
            }
        >
            {label}
        </button>
    }
}

/// How the panel shows `asked`, an offer `page` asks, to the store's
/// account.
fn row(
    s: &ClientState,
    page: &CampaignPageView,
    asked: &AskedOffer,
    name: &impl Fn(&CardCode) -> String,
) -> OfferRow {
    let card = name(&asked.card);
    let (text, answers) = if let Some(named) = &asked.investigator {
        (
            format!("{card} is offered to {}.", name(named)),
            vec![
                (
                    "Accept".to_string(),
                    OfferAnswer::Accepted {
                        investigator: named.clone(),
                    },
                ),
                ("Decline".to_string(), OfferAnswer::Declined),
            ],
        )
    } else {
        let creator = page
            .membership
            .member_name(page.membership.creator)
            .unwrap_or_default();
        let living = page
            .investigators
            .iter()
            .filter(|seated| seated.fate == InvestigatorFate::Alive)
            .map(|seated| {
                (
                    name(&seated.investigator),
                    OfferAnswer::Accepted {
                        investigator: seated.investigator.clone(),
                    },
                )
            });
        (
            format!("{card} is offered to an investigator chosen by {creator}."),
            living
                .chain([("Nobody".to_string(), OfferAnswer::Declined)])
                .collect(),
        )
    };
    let answer = match (&asked.answer, &asked.investigator) {
        (None, _) => "Unanswered.".to_string(),
        (Some(OfferAnswer::Accepted { .. }), Some(_)) => "Accepted.".to_string(),
        (Some(OfferAnswer::Declined), Some(_)) => "Declined.".to_string(),
        (Some(OfferAnswer::Accepted { investigator }), None) => {
            format!("Given to {}.", name(investigator))
        }
        (Some(OfferAnswer::Declined), None) => "Given to nobody.".to_string(),
    };
    let choices = answers
        .into_iter()
        .filter_map(|(label, answer)| {
            let unavailable = match offer(
                s,
                CampaignPageCommand::AnswerOffer {
                    offer: asked.offer,
                    answer: &answer,
                },
            ) {
                Offer::Enabled => None,
                Offer::Disabled(reason) => Some(reason),
                Offer::LeftOut => return None,
            };
            Some(Choice {
                offer: asked.offer,
                label,
                chosen: asked.answer.as_ref() == Some(&answer),
                answer,
                unavailable,
            })
        })
        .collect();
    OfferRow {
        text,
        answer,
        choices,
    }
}
