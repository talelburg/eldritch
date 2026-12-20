//! Every command for the creator, a holder, another member and a non-member,
//! then each refusal that turns on how the campaign stands.
//!
//! Tal (1) created the campaign and holds Roland, Sam (2) holds Daisy, Alex
//! (3) is a member holding nothing, and Jo (4) is no member.

use cards::decks::WeaknessChoice;
use cards::impls::{
    agnes_baker, automatic_45, daisy_walker, roland_banks, skids_otoole, wendy_adams,
};

use super::*;

const TAL: AccountId = AccountId(1);
const SAM: AccountId = AccountId(2);
const ALEX: AccountId = AccountId(3);
const JO: AccountId = AccountId(4);

/// Who sends a command, in the order each row of a table names them.
const SENDERS: [AccountId; 4] = [TAL, SAM, ALEX, JO];

const DAISY_ID: InvestigatorId = InvestigatorId(1);
const ROLAND_ID: InvestigatorId = InvestigatorId(2);

fn members() -> Vec<Member> {
    [(TAL, "Tal"), (SAM, "Sam"), (ALEX, "Alex")]
        .into_iter()
        .map(|(account, name)| Member {
            account,
            display_name: name.to_string(),
        })
        .collect()
}

fn pick(investigator: CardCode, account: AccountId) -> Pick {
    Pick {
        investigator,
        account,
        weakness: WeaknessChoice::Fixed,
    }
}

/// Sam's Daisy in position 1, then Tal's Roland.
fn picks() -> Vec<Pick> {
    vec![pick(daisy_walker::CODE, SAM), pick(roland_banks::CODE, TAL)]
}

fn in_lobby<'a>(members: &'a [Member], picks: &'a [Pick]) -> Standing<'a> {
    Standing {
        creator: TAL,
        members,
        stage: Stage::Lobby { picks },
    }
}

/// Sam holds Daisy and Tal Roland, in a game with a prompt waiting unless
/// it is finished.
fn assigned() -> Assignment {
    Assignment::from_iter([(DAISY_ID, SAM), (ROLAND_ID, TAL)])
}

fn playing<'a>(members: &'a [Member], assigned: &'a Assignment, finished: bool) -> Standing<'a> {
    Standing {
        creator: TAL,
        members,
        stage: Stage::Playing {
            assigned,
            prompt_waiting: !finished,
        },
    }
}

/// What [`check`] answers each of [`SENDERS`] sending `command`, each refusal
/// with its kind.
fn verdicts(
    standing: Standing<'_>,
    command: Command<'_>,
) -> Vec<Result<(), (Refused, RefusalKind)>> {
    SENDERS
        .iter()
        .map(|&account| with_kind(check(standing, account, command)))
        .collect()
}

/// `verdict`, each refusal paired with its kind.
fn with_kind(verdict: Result<(), Refused>) -> Result<(), (Refused, RefusalKind)> {
    verdict.map_err(|refused| {
        let kind = refused.kind();
        (refused, kind)
    })
}

fn lobby_refusal(refusal: LobbyRefusal, kind: RefusalKind) -> Result<(), (Refused, RefusalKind)> {
    Err((Refused::Lobby(refusal), kind))
}

fn not_yours(refusal: LobbyRefusal) -> Result<(), (Refused, RefusalKind)> {
    lobby_refusal(refusal, RefusalKind::NotYours)
}

fn not_now(refusal: LobbyRefusal) -> Result<(), (Refused, RefusalKind)> {
    lobby_refusal(refusal, RefusalKind::NotNow)
}

/// Sent by a non-member, every lobby command's verdict.
fn lobby_non_member() -> Result<(), (Refused, RefusalKind)> {
    not_yours(LobbyRefusal::SenderNotAMember)
}

/// The verdicts of `command` sent to the lobby of [`members`] and [`picks`].
fn in_the_lobby(command: LobbyCommand<'_>) -> Vec<Result<(), (Refused, RefusalKind)>> {
    let (members, picks) = (members(), picks());
    verdicts(in_lobby(&members, &picks), Command::Lobby(command))
}

#[test]
fn every_member_may_take_a_free_investigator_and_a_non_member_may_not() {
    assert_eq!(
        in_the_lobby(LobbyCommand::Take(&agnes_baker::CODE)),
        [Ok(()), Ok(()), Ok(()), lobby_non_member()]
    );
}

#[test]
fn only_its_holder_may_give_up_a_pick() {
    let not_your_pick = || {
        not_yours(LobbyRefusal::NotYourPick {
            investigator: daisy_walker::CODE,
        })
    };
    assert_eq!(
        in_the_lobby(LobbyCommand::GiveUp(&daisy_walker::CODE)),
        [not_your_pick(), Ok(()), not_your_pick(), lobby_non_member()]
    );
}

#[test]
fn only_its_holder_may_set_a_picks_weakness() {
    let not_your_pick = || {
        not_yours(LobbyRefusal::NotYourPick {
            investigator: daisy_walker::CODE,
        })
    };
    assert_eq!(
        in_the_lobby(LobbyCommand::SetWeakness(&daisy_walker::CODE)),
        [not_your_pick(), Ok(()), not_your_pick(), lobby_non_member()]
    );
}

#[test]
fn only_the_creator_may_move_an_investigator_along_the_seating() {
    assert_eq!(
        in_the_lobby(LobbyCommand::MoveInSeating(
            &daisy_walker::CODE,
            Direction::Later
        )),
        [
            Ok(()),
            not_yours(LobbyRefusal::NotCreator),
            not_yours(LobbyRefusal::NotCreator),
            lobby_non_member()
        ]
    );
}

#[test]
fn only_the_creator_may_set_the_lead() {
    assert_eq!(
        in_the_lobby(LobbyCommand::SetLead(&roland_banks::CODE)),
        [
            Ok(()),
            not_yours(LobbyRefusal::NotCreator),
            not_yours(LobbyRefusal::NotCreator),
            lobby_non_member()
        ]
    );
}

#[test]
fn only_the_creator_may_start() {
    assert_eq!(
        in_the_lobby(LobbyCommand::Start),
        [
            Ok(()),
            not_yours(LobbyRefusal::NotCreator),
            not_yours(LobbyRefusal::NotCreator),
            lobby_non_member()
        ]
    );
}

#[test]
fn every_member_but_the_creator_may_leave() {
    assert_eq!(
        in_the_lobby(LobbyCommand::Leave),
        [
            not_yours(LobbyRefusal::CreatorStays),
            Ok(()),
            Ok(()),
            lobby_non_member()
        ]
    );
}

#[test]
fn only_the_creator_may_remove_a_member() {
    assert_eq!(
        in_the_lobby(LobbyCommand::Remove(ALEX)),
        [
            Ok(()),
            not_yours(LobbyRefusal::NotCreator),
            not_yours(LobbyRefusal::NotCreator),
            lobby_non_member()
        ]
    );
}

#[test]
fn the_creator_and_the_holder_may_reassign_an_investigator_and_nobody_else() {
    let (members, assigned) = (members(), assigned());
    assert_eq!(
        verdicts(
            playing(&members, &assigned, false),
            Command::Reassign {
                investigator: DAISY_ID,
                to: ALEX
            }
        ),
        [
            Ok(()),
            Ok(()),
            Err((
                Refused::Reassign(ReassignRefusal::NotHolder),
                RefusalKind::NotYours
            )),
            Err((
                Refused::Reassign(ReassignRefusal::SenderNotAMember),
                RefusalKind::NotYours
            ))
        ]
    );
}

#[test]
fn only_the_creator_may_delete_the_campaign() {
    let verdicts: Vec<_> = SENDERS
        .iter()
        .map(|&account| with_kind(delete(TAL, account)))
        .collect();
    let not_creator = || Err((Refused::NotCreator, RefusalKind::NotYours));
    assert_eq!(
        verdicts,
        [Ok(()), not_creator(), not_creator(), not_creator()]
    );
}

/// What the creator, Tal, is told of `command` sent to the lobby of
/// [`members`] and `picks`.
fn tals(picks: &[Pick], command: LobbyCommand<'_>) -> Result<(), (Refused, RefusalKind)> {
    let members = members();
    with_kind(check(
        in_lobby(&members, picks),
        TAL,
        Command::Lobby(command),
    ))
}

#[test]
fn taking_an_investigator_already_taken_is_not_possible_now() {
    assert_eq!(
        tals(&picks(), LobbyCommand::Take(&daisy_walker::CODE)),
        not_now(LobbyRefusal::Taken {
            investigator: daisy_walker::CODE,
            by: SAM
        })
    );
}

#[test]
fn a_fifth_take_is_not_possible_now() {
    let full = [
        picks(),
        vec![pick(agnes_baker::CODE, SAM), pick(skids_otoole::CODE, SAM)],
    ]
    .concat();
    assert_eq!(
        tals(&full, LobbyCommand::Take(&wendy_adams::CODE)),
        not_now(LobbyRefusal::LobbyFull)
    );
}

#[test]
fn taking_an_investigator_outside_the_pool_is_not_possible_now() {
    assert_eq!(
        tals(&picks(), LobbyCommand::Take(&automatic_45::CODE)),
        not_now(LobbyRefusal::NotInPool {
            investigator: automatic_45::CODE
        })
    );
}

#[test]
fn starting_with_nobody_picked_is_not_possible_now() {
    assert_eq!(
        tals(&[], LobbyCommand::Start),
        not_now(LobbyRefusal::NoPicks)
    );
}

#[test]
fn moving_past_the_end_of_the_seating_is_not_possible_now() {
    let no_neighbour = |investigator| not_now(LobbyRefusal::NoNeighbour { investigator });
    assert_eq!(
        tals(
            &picks(),
            LobbyCommand::MoveInSeating(&daisy_walker::CODE, Direction::Earlier)
        ),
        no_neighbour(daisy_walker::CODE)
    );
    assert_eq!(
        tals(
            &picks(),
            LobbyCommand::MoveInSeating(&roland_banks::CODE, Direction::Later)
        ),
        no_neighbour(roland_banks::CODE)
    );
}

#[test]
fn moving_or_starring_an_investigator_nobody_picked_is_not_possible_now() {
    let not_picked = || {
        not_now(LobbyRefusal::NotPicked {
            investigator: wendy_adams::CODE,
        })
    };
    assert_eq!(
        tals(
            &picks(),
            LobbyCommand::MoveInSeating(&wendy_adams::CODE, Direction::Later)
        ),
        not_picked()
    );
    assert_eq!(
        tals(&picks(), LobbyCommand::SetLead(&wendy_adams::CODE)),
        not_picked()
    );
}

#[test]
fn removing_the_creator_is_not_theirs_and_removing_a_non_member_is_not_possible_now() {
    assert_eq!(
        tals(&picks(), LobbyCommand::Remove(TAL)),
        not_yours(LobbyRefusal::CreatorStays)
    );
    assert_eq!(
        tals(&picks(), LobbyCommand::Remove(JO)),
        not_now(LobbyRefusal::NotAMember)
    );
}

#[test]
fn a_lobby_command_once_the_campaign_is_playing_is_not_possible_now() {
    let (members, assigned) = (members(), assigned());
    let verdicts = verdicts(
        playing(&members, &assigned, false),
        Command::Lobby(LobbyCommand::Take(&agnes_baker::CODE)),
    );
    assert_eq!(
        verdicts,
        [
            not_now(LobbyRefusal::Started),
            not_now(LobbyRefusal::Started),
            not_now(LobbyRefusal::Started),
            lobby_non_member()
        ]
    );
}

#[test]
fn a_reassignment_in_the_lobby_is_not_possible_now() {
    let (members, picks) = (members(), picks());
    let verdicts = verdicts(
        in_lobby(&members, &picks),
        Command::Reassign {
            investigator: DAISY_ID,
            to: ALEX,
        },
    );
    let not_started = || Err((Refused::NotStarted, RefusalKind::NotNow));
    assert_eq!(
        verdicts,
        [
            not_started(),
            not_started(),
            not_started(),
            Err((
                Refused::Reassign(ReassignRefusal::SenderNotAMember),
                RefusalKind::NotYours
            ))
        ]
    );
}

/// What Tal, the creator, is told of reassigning `investigator` to `to` in
/// the game of [`assigned`], finished or not.
fn tal_reassigns(
    investigator: InvestigatorId,
    to: AccountId,
    finished: bool,
) -> Result<(), (Refused, RefusalKind)> {
    let (members, assigned) = (members(), assigned());
    with_kind(check(
        playing(&members, &assigned, finished),
        TAL,
        Command::Reassign { investigator, to },
    ))
}

#[test]
fn reassigning_in_a_finished_game_is_nobodys() {
    assert_eq!(
        tal_reassigns(DAISY_ID, ALEX, true),
        Err((
            Refused::Reassign(ReassignRefusal::NoPrompt),
            RefusalKind::NotYours
        ))
    );
}

#[test]
fn reassigning_to_the_holder_or_a_non_member_is_not_possible_now() {
    let not_now = |refusal| Err((Refused::Reassign(refusal), RefusalKind::NotNow));
    assert_eq!(
        tal_reassigns(DAISY_ID, SAM, false),
        not_now(ReassignRefusal::AlreadyHolds)
    );
    assert_eq!(
        tal_reassigns(DAISY_ID, JO, false),
        not_now(ReassignRefusal::NotAMember)
    );
    assert_eq!(
        tal_reassigns(InvestigatorId(9), ALEX, false),
        not_now(ReassignRefusal::UnknownInvestigator)
    );
}
