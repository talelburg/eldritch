//! Who a campaign waits on, as one account sees it: what its row on "Your
//! campaigns" says at the right (GLOSSARY **Needs you**).
//!
//! One pure function per stage: [`in_lobby`], [`between_scenarios`] and
//! [`at_prompt`]. The first two are built on [`permission::begin_waits`] and
//! [`permission::start_waits`], which also refuse Begin campaign and Start and
//! are listed beside them, so the row can't disagree with either. The server
//! sends the answer in the listing, and the client words it.

use card_dsl::card_data::CardCode;
use serde::{Deserialize, Serialize};

use crate::campaign_page::{CampaignInvestigator, CampaignPageRefusal};
use crate::lobby::{LobbyRefusal, Pick};
use crate::membership::Membership;
use crate::offer::{AskedOffer, OfferAnswer};
use crate::permission::{self, CampaignPageCommand, Stage, Standing};
use crate::AccountId;

/// Who a campaign waits on, told to one account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitsOn {
    /// The account it is told to, for each of these. Never empty.
    You(Vec<Need>),
    /// Other accounts, each once. Empty only for a game with no prompt
    /// waiting.
    Others(Vec<AccountId>),
    /// The creator, another account, to press Begin campaign: nothing else is
    /// left.
    CreatorToBegin,
    /// The creator, another account, to press Start: nothing else is left.
    CreatorToStart,
    /// An investigator to join: nobody's click can move the campaign on.
    Investigator,
    /// The next scenario to be built, which a deploy does.
    NextScenario,
}

/// One thing a campaign needs an account to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Need {
    /// Answer the prompt waiting on this investigator of theirs.
    Prompt(CardCode),
    /// Mark this investigator of theirs ready.
    NotReady(CardCode),
    /// Take or decline `card`, offered to `investigator`, one of theirs.
    Offer {
        /// The card offered.
        card: CardCode,
        /// The investigator offered it.
        investigator: CardCode,
    },
    /// Choose who earns this card, which the creator does for an offer naming
    /// nobody.
    ChooseWhoEarns(CardCode),
    /// Press Begin campaign: nothing else is left.
    Begin,
    /// Press Start: nothing else is left.
    Start,
}

impl WaitsOn {
    /// Whether it waits on the account it is told to.
    #[must_use]
    pub fn needs_you(&self) -> bool {
        matches!(self, Self::You(_))
    }

    /// The other accounts it waits on by name: none for the creator, whom the
    /// listing names anyway.
    #[must_use]
    pub fn others(&self) -> &[AccountId] {
        match self {
            Self::Others(accounts) => accounts,
            Self::You(_)
            | Self::CreatorToBegin
            | Self::CreatorToStart
            | Self::Investigator
            | Self::NextScenario => &[],
        }
    }

    /// `needs`, each with the account that can meet it, as `account` is told
    /// them: its own if it has any, and otherwise the accounts that have one.
    /// `None` if there are none.
    fn among(needs: Vec<(AccountId, Need)>, account: AccountId) -> Option<Self> {
        if needs.is_empty() {
            return None;
        }
        let mut others = Vec::new();
        let mut yours = Vec::new();
        for (needed, need) in needs {
            if needed == account {
                yours.push(need);
            } else if !others.contains(&needed) {
                others.push(needed);
            }
        }
        Some(if yours.is_empty() {
            Self::Others(others)
        } else {
            Self::You(yours)
        })
    }
}

/// Who a lobby `creator` created, with `picks`, waits on, as `account` is
/// told.
///
/// Each unready pick needs its member. An empty lobby waits for an
/// investigator, and otherwise it is the creator's to begin.
#[must_use]
pub fn in_lobby(creator: AccountId, picks: &[Pick], account: AccountId) -> WaitsOn {
    let mut needs = Vec::new();
    for wait in permission::begin_waits(picks) {
        match wait {
            LobbyRefusal::NoPicks => return WaitsOn::Investigator,
            LobbyRefusal::NotReady { investigators } => {
                needs.extend(
                    picks
                        .iter()
                        .filter(|pick| investigators.contains(&pick.investigator))
                        .map(|pick| (pick.account, Need::NotReady(pick.investigator.clone()))),
                );
            }
            other => unreachable!("in_lobby: Begin campaign waits for no {other:?}"),
        }
    }
    WaitsOn::among(needs, account).unwrap_or(if account == creator {
        WaitsOn::You(vec![Need::Begin])
    } else {
        WaitsOn::CreatorToBegin
    })
}

/// Who a campaign of `membership` on its campaign page waits on, with
/// `investigators`, asking `offers`, whose next scenario is `scenario_built`
/// or not, as `account` is told.
///
/// Each unready investigator playing needs their holder, each unanswered
/// offer naming an investigator needs theirs, and each naming nobody needs the
/// creator, once the campaign has a living investigator, whom it can be given
/// to. Before that the only answer is nobody, so the row doesn't push the
/// creator to turn the card down. With none of those, it waits for an
/// investigator to join if nobody is playing, then for its next scenario to be
/// built, and otherwise it is the creator's to start.
///
/// # Panics
///
/// If an offer in `offers` names an investigator not in `investigators`: the
/// page asks none ([`AskedOffer`]).
#[must_use]
pub fn between_scenarios(
    membership: &Membership,
    investigators: &[CampaignInvestigator],
    offers: &[AskedOffer],
    scenario_built: bool,
    account: AccountId,
) -> WaitsOn {
    let creator = membership.creator;
    let holder = |code: &CardCode| {
        investigators
            .iter()
            .find(|seated| seated.investigator == *code)
            .map(|seated| seated.holder)
            .expect("between_scenarios: Start waits only for the page's own investigators")
    };
    let mut needs = Vec::new();
    let mut for_an_investigator = false;
    let mut for_the_scenario = false;
    for wait in permission::start_waits(investigators, offers, scenario_built) {
        match wait {
            CampaignPageRefusal::NobodyPlaying => for_an_investigator = true,
            CampaignPageRefusal::NotReady { investigators } => needs.extend(
                investigators
                    .into_iter()
                    .map(|code| (holder(&code), Need::NotReady(code))),
            ),
            CampaignPageRefusal::OfferUnanswered {
                card,
                investigator: Some(investigator),
            } => needs.push((holder(&investigator), Need::Offer { card, investigator })),
            CampaignPageRefusal::OfferUnanswered {
                card,
                investigator: None,
            } => {
                // With nobody to give it to, nobody is alive, so Start waits
                // for someone to play too.
                if can_be_given(membership, investigators, offers, &card) {
                    needs.push((creator, Need::ChooseWhoEarns(card)));
                }
            }
            CampaignPageRefusal::NotBuilt => for_the_scenario = true,
            other => unreachable!("between_scenarios: Start waits for no {other:?}"),
        }
    }
    WaitsOn::among(needs, account).unwrap_or(if for_an_investigator {
        WaitsOn::Investigator
    } else if for_the_scenario {
        WaitsOn::NextScenario
    } else if account == creator {
        WaitsOn::You(vec![Need::Start])
    } else {
        WaitsOn::CreatorToStart
    })
}

/// Whether the creator may give `card`, which one of `offers` offers to
/// nobody, to any of `investigators`: asked of the offer's own rule, through
/// the check that would accept the answer.
fn can_be_given(
    membership: &Membership,
    investigators: &[CampaignInvestigator],
    offers: &[AskedOffer],
    card: &CardCode,
) -> bool {
    // Start's own waits are left out of an answer's check, so whether the
    // scenario is built changes nothing here.
    let standing = Standing {
        membership,
        stage: Stage::CampaignPage {
            investigators,
            offers,
            scenario_built: true,
            ended: false,
        },
    };
    offers
        .iter()
        .filter(|asked| asked.investigator.is_none() && asked.card == *card)
        .any(|asked| {
            investigators.iter().any(|seated| {
                let answer = OfferAnswer::Accepted {
                    investigator: seated.investigator.clone(),
                };
                permission::check_campaign_page(
                    standing,
                    membership.creator,
                    CampaignPageCommand::AnswerOffer {
                        offer: asked.offer,
                        answer: &answer,
                    },
                )
                .is_ok()
            })
        })
}

/// Who a game's prompt waits on, as `account` is told: `waited` is each
/// investigator it waits on with their holder, in the order the prompt names
/// them, and empty with no prompt waiting.
#[must_use]
pub fn at_prompt(
    waited: impl IntoIterator<Item = (AccountId, CardCode)>,
    account: AccountId,
) -> WaitsOn {
    let needs = waited
        .into_iter()
        .map(|(holder, investigator)| (holder, Need::Prompt(investigator)))
        .collect();
    WaitsOn::among(needs, account).unwrap_or(WaitsOn::Others(Vec::new()))
}

#[cfg(test)]
mod tests;
