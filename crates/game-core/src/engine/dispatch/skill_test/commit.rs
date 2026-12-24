//! The commit window: who may commit which cards to a skill test, under
//! which limits, and the prompts that ask the committer and each helper.

use std::collections::BTreeMap;

use card_dsl::card_data::{CardCode, CardKind};

use crate::card_registry::CardRegistry;
use crate::engine::dispatch::skill_test::substitution::skill_name;
use crate::engine::dispatch::skill_test::verdict::current_difficulty;
use crate::engine::dispatch::{choice, cursor, hand_pick};
use crate::engine::outcome::{InputRequest, PickCount};
use crate::state::{GameState, InvestigatorId, SkillKind};

/// The next helper of the in-flight test's [commit
/// queue](crate::state::SkillTestStep::NextHelper) after `after` (`None`: the first), or
/// `None` when no helper is left.
///
/// A helper is an Active investigator other than the performer, at the
/// performer's location, holding a candidate ([`helper_candidates`]) now. The
/// walk is in player order, so with `after` it resumes past them.
pub(super) fn next_helper(
    state: &GameState,
    cards: &CardRegistry,
    after: Option<InvestigatorId>,
) -> Option<InvestigatorId> {
    let test = state.current_skill_test()?;
    let performer = test.investigator;
    let location = state.investigators.get(&performer)?.current_location?;
    let colocated = cursor::active_investigators_at(state, location);
    let start = after.map_or(0, |after| {
        colocated
            .iter()
            .position(|id| *id == after)
            .map_or(colocated.len(), |i| i + 1)
    });
    colocated[start..]
        .iter()
        .copied()
        .filter(|id| *id != performer)
        .find(|&helper| !helper_candidates(state, cards, helper).is_empty())
}

/// The hand indices of `helper`'s cards they may commit to the in-flight test,
/// which another investigator performs: the helper prompt's candidates, and
/// what [`next_helper`] reads to skip a helper with none.
///
/// None while the performer is resolving a card with peril. `glossary/Peril.md`:
/// *"Those players cannot […] commit cards to that investigator's skill test(s)
/// while the peril encounter is resolving."* A test somebody else performs in
/// the meantime takes commits as usual.
fn helper_candidates(state: &GameState, cards: &CardRegistry, helper: InvestigatorId) -> Vec<u8> {
    let Some(test) = state.current_skill_test() else {
        return Vec::new();
    };
    if state.drew_resolving_peril_card(test.investigator) {
        return Vec::new();
    }
    commit_candidates(
        state,
        cards,
        CommitBy {
            committer: helper,
            performer: test.investigator,
        },
        test.skill,
    )
}

/// What a helper of the in-flight test is asked (the
/// [`AwaitingHelperCommit`](crate::state::SkillTestStep::AwaitingHelperCommit) step): commit
/// at most one of their candidates ([`helper_candidates`]) to the performer's
/// test, or none. Appendix II, ST.2: *"Each other investigator at the same
/// location as the investigator performing the skill test may commit one card
/// with an appropriate skill icon to this test."* The text names the
/// performer's test and its difficulty. The answer
/// resumes via `finish_skill_test`, which rejects a pick of more than one. One
/// of the [prompt table](crate::engine::dispatch::prompt::request)'s helpers.
pub(in crate::engine::dispatch) fn helper_commit_request(
    state: &GameState,
    cards: &CardRegistry,
    helper: InvestigatorId,
) -> InputRequest {
    let test = state
        .current_skill_test()
        .expect("helper_commit_request: in-flight test must exist");
    let candidates = helper_candidates(state, cards, helper);
    let ask = format!(
        "Commit up to one card to {}'s {} test (difficulty {}).",
        choice::investigator_name(state, test.investigator),
        skill_name(test.skill),
        current_difficulty(state, cards),
    );
    commit_prompt(state, cards, helper, &ask, &candidates, PickCount::up_to(1))
}

/// What a skill test at the performer's commit window asks (the
/// `AwaitingCommit` step), after every helper has answered. The test parks
/// there for the performer's commit; a Resolution frame pushed *above* it is a
/// mid-test window. The commit `ResolveInput` resumes via `finish_skill_test`.
/// One of the [prompt table](crate::engine::dispatch::prompt::request)'s helpers.
///
/// It offers only the cards that may be committed ([`commit_candidates`]), so
/// a card ST.2 forbids, or a copy past its title's "Max N committed per skill
/// test", is never offered rather than rejected once chosen. The count admits
/// every offered card.
///
/// The text does not list the cards committed so far: the client's skill-test
/// panel shows each one with its committer.
pub(in crate::engine::dispatch) fn commit_request(
    state: &GameState,
    cards: &CardRegistry,
) -> InputRequest {
    let test = state
        .current_skill_test()
        .expect("commit_request: in-flight test must exist");
    let (investigator, skill) = (test.investigator, test.skill);
    let candidates = commit_candidates(
        state,
        cards,
        CommitBy {
            committer: investigator,
            performer: investigator,
        },
        skill,
    );
    // The difficulty as it stands at the commit window — what a player
    // decides how many cards to commit against. ST.6 re-reads it.
    let ask = format!(
        "Commit cards to the {} test (difficulty {}).",
        skill_name(skill),
        current_difficulty(state, cards),
    );
    let count = PickCount::up_to(candidates.len());
    commit_prompt(state, cards, investigator, &ask, &candidates, count)
}

/// A commit prompt to `committer`, offering their hand cards at `candidates`:
/// `ask`, and how to commit nothing. The shared body of
/// [`helper_commit_request`] and [`commit_request`].
fn commit_prompt(
    state: &GameState,
    cards: &CardRegistry,
    committer: InvestigatorId,
    ask: &str,
    candidates: &[u8],
    count: PickCount,
) -> InputRequest {
    InputRequest::pick_multiple(
        format!("{ask} An empty selection commits no cards."),
        hand_pick::options(state, cards, committer, candidates),
        count,
    )
}

/// What a skill test at its result pause asks (the `AcknowledgeOutcome` step,
/// under `interactive_acknowledge`): a cosmetic `Confirm`. One of the
/// [prompt table](crate::engine::dispatch::prompt::request)'s helpers.
pub(in crate::engine::dispatch) fn acknowledge_request() -> InputRequest {
    InputRequest::confirm("Acknowledge the skill-test result.")
}

/// Who is committing, to whose test: the two differ once another investigator
/// at the same location may commit.
#[derive(Debug, Clone, Copy)]
pub(super) struct CommitBy {
    /// The investigator whose hand the cards come from.
    pub(super) committer: InvestigatorId,
    /// The investigator performing the test.
    pub(super) performer: InvestigatorId,
}

/// The hand indices of the committer's cards that may be committed to a test
/// of `skill`, in hand order: the commit window's candidates. Each passes
/// [`may_commit`], and a title under a commit cap contributes only its first
/// copies in hand, as many as [`remaining_allowance`] leaves, counting every
/// committer's cards so far.
///
/// `glossary/Limits_and_Maximums.md`: *"If a maximum includes the word
/// \"committed\" (For example, \"Max 1 committed per skill test\"), it imposes
/// a maximum number of copies of that card that can be committed to skill
/// tests during the designated period."* Copies of a title are identical, so
/// offering the first `left` of them loses no real choice, and no pick of the
/// offered cards can exceed the cap. The prompt and the resume both read this
/// list, so the trim lives here rather than in the prompt alone: option ids
/// would otherwise map to different hand cards on resume.
pub(super) fn commit_candidates(
    state: &GameState,
    cards: &CardRegistry,
    by: CommitBy,
    skill: SkillKind,
) -> Vec<u8> {
    // Copies of each capped title taken into the list so far.
    let mut taken: BTreeMap<String, u8> = BTreeMap::new();
    hand_pick::candidates(state, by.committer, |code| {
        if !may_commit(cards, code, by, skill) {
            return false;
        }
        let Some(left) = remaining_allowance(state, cards, code) else {
            return true;
        };
        let title = cards
            .metadata_for(code)
            .expect("commit_candidates: a capped card has a registry entry")
            .name
            .clone();
        let copies = taken.entry(title).or_insert(0);
        if *copies < left {
            *copies += 1;
            true
        } else {
            false
        }
    })
}

/// How many more copies of `code`'s title may be committed to the in-flight
/// test, under its printed "Max N committed per skill test" (`CardKind::Skill`'s
/// `commit_limit`, Guts 01089), or `None` if the card has no cap or no registry
/// entry.
///
/// The cap counts every committer, and keys on the title rather than the code.
/// `glossary/Limits_and_Maximums.md`: a limit *"imposes a maximum across all
/// copies of a card (by title) for all players."*
///
/// The one reading of the cap: the commit window's candidates
/// ([`commit_candidates`]) take it from here, and the resume re-derives those
/// candidates, so the prompt and the resume can't disagree.
fn remaining_allowance(state: &GameState, cards: &CardRegistry, code: &CardCode) -> Option<u8> {
    let meta = cards.metadata_for(code)?;
    let CardKind::Skill {
        commit_limit: Some(limit),
        ..
    } = meta.kind
    else {
        return None;
    };
    let committed = state.current_skill_test().map_or(0, |test| {
        test.committed
            .iter()
            .filter(|card| {
                cards
                    .metadata_for(&card.code)
                    .is_some_and(|m| m.name == meta.name)
            })
            .count()
    });
    Some(limit.saturating_sub(u8::try_from(committed).unwrap_or(u8::MAX)))
}

/// Whether the card `code` may be committed to a test of `skill`, on its own.
///
/// RR Appendix II ST.2: *"An appropriate skill icon is either one that matches
/// the skill being tested, or a wild icon. […] Cards that lack an appropriate
/// skill icon may not be committed to a skill test."* Without this, commit is a
/// free discard outlet for any card in hand — a weakness included.
///
/// `skill` is the test's skill *as it stands at the commit window*, so a
/// substitution that already rewrote it (Mind over Matter 01036 makes the test
/// an Intellect test) is what the icons are matched against.
///
/// A card with no registry entry is unconstrained, matching
/// [`remaining_allowance`] and `push_icons`: engine-only tests run
/// against a registry that knows no real cards.
fn may_commit(cards: &CardRegistry, code: &CardCode, by: CommitBy, skill: SkillKind) -> bool {
    let Some(meta) = cards.metadata_for(code) else {
        return true;
    };
    // Opportunist 01053: *"Commit only to a skill test you are performing."*
    let own_test_only = matches!(
        meta.kind,
        CardKind::Skill {
            commit_only_to_own_test: true,
            ..
        }
    );
    meta.skill_icons().appropriate_for(skill) && !(own_test_only && by.committer != by.performer)
}
