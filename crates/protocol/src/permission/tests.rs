//! Every command for the creator, a holder, another member and a non-member,
//! then each refusal that turns on how the campaign stands.
//!
//! Tal (1) created the campaign and holds Roland, Sam (2) holds Daisy, Alex
//! (3) is a member holding nothing, and Jo (4) is no member. In the lobby
//! they are picks, on the campaign page its investigators, Daisy first, and
//! in a game the assignment.

use cards::impls::{
    agnes_baker, daisy_walker, lita_chantler, roland_banks, skids_otoole, wendy_adams,
};

use game_core::state::InvestigatorFate;

use super::*;
use crate::fixtures;

const TAL: AccountId = AccountId(1);
const SAM: AccountId = AccountId(2);
const ALEX: AccountId = AccountId(3);
const JO: AccountId = AccountId(4);

/// Who sends a command, in the order each row of a table names them.
const SENDERS: [AccountId; 4] = [TAL, SAM, ALEX, JO];

const DAISY_ID: InvestigatorId = InvestigatorId(1);
const ROLAND_ID: InvestigatorId = InvestigatorId(2);

/// Tal's campaign, with Sam and Alex.
fn membership() -> Membership {
    fixtures::membership(TAL, &[(TAL, "Tal"), (SAM, "Sam"), (ALEX, "Alex")])
}

/// Sam's Daisy in position 1, then Tal's Roland, each marked ready.
fn picks() -> Vec<Pick> {
    vec![
        fixtures::ready(fixtures::pick(daisy_walker::CODE, SAM)),
        fixtures::ready(fixtures::pick(roland_banks::CODE, TAL)),
    ]
}

/// [`picks`], with neither marked ready.
fn unready_picks() -> Vec<Pick> {
    picks()
        .into_iter()
        .map(|pick| Pick {
            ready: false,
            ..pick
        })
        .collect()
}

/// Sam's Daisy in position 1, then Tal's Roland, on the campaign page, each
/// marked ready.
fn investigators() -> Vec<CampaignInvestigator> {
    fixtures::seated(picks())
}

/// On the campaign page, with `investigators` and a next scenario that is
/// built.
fn on_the_page<'a>(
    membership: &'a Membership,
    investigators: &'a [CampaignInvestigator],
) -> Standing<'a> {
    Standing {
        membership,
        stage: Stage::CampaignPage {
            investigators,
            scenario_built: true,
            offers: &[],
            ended: false,
        },
    }
}

fn in_lobby<'a>(membership: &'a Membership, picks: &'a [Pick]) -> Standing<'a> {
    Standing {
        membership,
        stage: Stage::Lobby { picks },
    }
}

/// Sam holds Daisy and Tal Roland, in a game with a prompt waiting unless
/// it is finished.
fn assigned() -> Assignment {
    Assignment::from_iter([(DAISY_ID, SAM), (ROLAND_ID, TAL)])
}

fn playing<'a>(
    membership: &'a Membership,
    assigned: &'a Assignment,
    finished: bool,
) -> Standing<'a> {
    Standing {
        membership,
        stage: Stage::Playing {
            assigned,
            prompt_waiting: !finished,
        },
    }
}

/// On its campaign page with a game that can't be resumed.
fn unresumable(membership: &Membership) -> Standing<'_> {
    Standing {
        membership,
        stage: Stage::Unresumable,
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

/// An import into the box that picks a new investigator, of a deck for
/// `investigator`.
fn pick(investigator: &CardCode) -> LobbyCommand<'_> {
    LobbyCommand::Import {
        investigator,
        replaces: None,
    }
}

/// Sent by a non-member, every lobby command's verdict.
fn lobby_non_member() -> Result<(), (Refused, RefusalKind)> {
    not_yours(LobbyRefusal::SenderNotAMember)
}

/// The verdicts of `command` sent to the lobby of [`membership`] and [`picks`].
fn in_the_lobby(command: LobbyCommand<'_>) -> Vec<Result<(), (Refused, RefusalKind)>> {
    let (membership, picks) = (membership(), picks());
    verdicts(in_lobby(&membership, &picks), Command::Lobby(command))
}

#[test]
fn every_member_may_pick_a_free_investigator_and_a_non_member_may_not() {
    assert_eq!(
        in_the_lobby(pick(&agnes_baker::CODE)),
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
fn only_its_holder_may_mark_a_pick_ready_or_take_the_mark_back() {
    let not_your_pick = || {
        not_yours(LobbyRefusal::NotYourPick {
            investigator: daisy_walker::CODE,
        })
    };
    for ready in [true, false] {
        assert_eq!(
            in_the_lobby(LobbyCommand::SetReady {
                investigator: &daisy_walker::CODE,
                ready
            }),
            [not_your_pick(), Ok(()), not_your_pick(), lobby_non_member()],
            "ready: {ready}"
        );
    }
}

#[test]
fn only_the_creator_may_begin_the_campaign() {
    assert_eq!(
        in_the_lobby(LobbyCommand::BeginCampaign),
        [
            Ok(()),
            not_yours(LobbyRefusal::NotCreator),
            not_yours(LobbyRefusal::NotCreator),
            lobby_non_member()
        ]
    );
}

/// The verdicts of `command` sent to the campaign page of [`membership`] and
/// [`investigators`].
fn on_the_campaign_page(
    command: CampaignPageCommand<'_>,
) -> Vec<Result<(), (Refused, RefusalKind)>> {
    let (membership, investigators) = (membership(), investigators());
    verdicts(
        on_the_page(&membership, &investigators),
        Command::CampaignPage(command),
    )
}

fn page_refusal(
    refusal: CampaignPageRefusal,
    kind: RefusalKind,
) -> Result<(), (Refused, RefusalKind)> {
    Err((Refused::CampaignPage(refusal), kind))
}

/// The verdicts of a campaign page command only the creator may give.
fn creator_only_on_the_page() -> [Result<(), (Refused, RefusalKind)>; 4] {
    let not_creator = || page_refusal(CampaignPageRefusal::NotCreator, RefusalKind::NotYours);
    [
        Ok(()),
        not_creator(),
        not_creator(),
        page_refusal(CampaignPageRefusal::SenderNotAMember, RefusalKind::NotYours),
    ]
}

#[test]
fn only_the_creator_may_move_an_investigator_along_the_seating() {
    assert_eq!(
        on_the_campaign_page(CampaignPageCommand::MoveInSeating(
            &daisy_walker::CODE,
            Direction::Later
        )),
        creator_only_on_the_page()
    );
}

#[test]
fn only_the_creator_may_set_the_lead() {
    assert_eq!(
        on_the_campaign_page(CampaignPageCommand::SetLead(&roland_banks::CODE)),
        creator_only_on_the_page()
    );
}

#[test]
fn only_its_holder_may_mark_an_investigator_ready_take_the_mark_back_or_update_their_deck() {
    let not_holder = || {
        page_refusal(
            CampaignPageRefusal::NotHolder {
                investigator: daisy_walker::CODE,
            },
            RefusalKind::NotYours,
        )
    };
    let daisy = daisy_walker::CODE;
    let set_ready = |ready| CampaignPageCommand::SetReady {
        investigator: &daisy,
        ready,
    };
    for command in [
        set_ready(true),
        set_ready(false),
        CampaignPageCommand::UpdateDeck(&daisy),
    ] {
        assert_eq!(
            on_the_campaign_page(command),
            [
                not_holder(),
                Ok(()),
                not_holder(),
                page_refusal(CampaignPageRefusal::SenderNotAMember, RefusalKind::NotYours)
            ],
            "{command:?}"
        );
    }
}

#[test]
fn only_the_creator_may_start() {
    assert_eq!(
        on_the_campaign_page(CampaignPageCommand::Start),
        creator_only_on_the_page()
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
    let (membership, assigned) = (membership(), assigned());
    assert_eq!(
        verdicts(
            playing(&membership, &assigned, false),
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
/// [`membership`] and `picks`.
fn tals(picks: &[Pick], command: LobbyCommand<'_>) -> Result<(), (Refused, RefusalKind)> {
    let membership = membership();
    with_kind(check(
        in_lobby(&membership, picks),
        TAL,
        Command::Lobby(command),
    ))
}

#[test]
fn picking_an_investigator_already_picked_is_not_possible_now() {
    assert_eq!(
        tals(&picks(), pick(&daisy_walker::CODE)),
        not_now(LobbyRefusal::Taken {
            investigator: daisy_walker::CODE,
            by: SAM
        })
    );
}

#[test]
fn a_fifth_pick_is_not_possible_now() {
    let full = [
        picks(),
        vec![
            fixtures::pick(agnes_baker::CODE, SAM),
            fixtures::pick(skids_otoole::CODE, SAM),
        ],
    ]
    .concat();
    assert_eq!(
        tals(&full, pick(&wendy_adams::CODE)),
        not_now(LobbyRefusal::LobbyFull)
    );
}

#[test]
fn beginning_with_nobody_picked_is_not_possible_now() {
    assert_eq!(
        tals(&[], LobbyCommand::BeginCampaign),
        not_now(LobbyRefusal::NoPicks)
    );
}

#[test]
fn beginning_before_every_pick_is_ready_is_not_possible_now_and_names_who_isnt() {
    let mut picks = unready_picks();
    assert_eq!(
        tals(&picks, LobbyCommand::BeginCampaign),
        not_now(LobbyRefusal::NotReady {
            investigators: vec![daisy_walker::CODE, roland_banks::CODE]
        })
    );
    picks[1].ready = true;
    assert_eq!(
        tals(&picks, LobbyCommand::BeginCampaign),
        not_now(LobbyRefusal::NotReady {
            investigators: vec![daisy_walker::CODE]
        })
    );
}

#[test]
fn begin_waits_for_a_pick_then_for_every_pick_to_be_ready() {
    assert_eq!(begin_waits(&[]), [LobbyRefusal::NoPicks]);
    assert_eq!(
        begin_waits(&unready_picks()),
        [LobbyRefusal::NotReady {
            investigators: vec![daisy_walker::CODE, roland_banks::CODE]
        }]
    );
    assert_eq!(begin_waits(&picks()), []);
}

/// What the creator, Tal, is told of Start on a campaign page with
/// `investigators` and a next scenario built or not.
fn tal_starts(
    investigators: &[CampaignInvestigator],
    scenario_built: bool,
) -> Result<(), (Refused, RefusalKind)> {
    let membership = membership();
    with_kind(check(
        Standing {
            membership: &membership,
            stage: Stage::CampaignPage {
                investigators,
                scenario_built,
                offers: &[],
                ended: false,
            },
        },
        TAL,
        Command::CampaignPage(CampaignPageCommand::Start),
    ))
}

#[test]
fn starting_before_everyone_is_ready_is_not_possible_now_and_names_who_isnt() {
    let mut investigators = fixtures::seated(unready_picks());
    investigators[0].ready = true;
    assert_eq!(
        tal_starts(&investigators, true),
        page_refusal(
            CampaignPageRefusal::NotReady {
                investigators: vec![roland_banks::CODE]
            },
            RefusalKind::NotNow
        )
    );
}

#[test]
fn starting_a_scenario_not_built_yet_is_not_possible_now() {
    assert_eq!(
        tal_starts(&investigators(), false),
        page_refusal(CampaignPageRefusal::NotBuilt, RefusalKind::NotNow)
    );
}

#[test]
fn start_waits_for_everyone_to_be_ready_and_for_the_scenario_to_be_built() {
    assert_eq!(
        start_waits(&fixtures::seated(unready_picks()), &[], false),
        [
            CampaignPageRefusal::NotReady {
                investigators: vec![daisy_walker::CODE, roland_banks::CODE]
            },
            CampaignPageRefusal::NotBuilt
        ]
    );
    assert_eq!(start_waits(&investigators(), &[], true), []);
}

#[test]
fn marking_an_investigator_the_campaign_lacks_ready_is_not_possible_now() {
    assert_eq!(
        tals_on_the_page(CampaignPageCommand::SetReady {
            investigator: &wendy_adams::CODE,
            ready: true
        }),
        page_refusal(
            CampaignPageRefusal::NotSeated {
                investigator: wendy_adams::CODE,
            },
            RefusalKind::NotNow
        )
    );
}

/// What the creator, Tal, is told of `command` sent to the campaign page of
/// [`membership`] and [`investigators`].
fn tals_on_the_page(command: CampaignPageCommand<'_>) -> Result<(), (Refused, RefusalKind)> {
    let (membership, investigators) = (membership(), investigators());
    with_kind(check(
        on_the_page(&membership, &investigators),
        TAL,
        Command::CampaignPage(command),
    ))
}

#[test]
fn moving_past_the_end_of_the_seating_is_not_possible_now() {
    let no_neighbour = |investigator| {
        page_refusal(
            CampaignPageRefusal::NoNeighbour { investigator },
            RefusalKind::NotNow,
        )
    };
    assert_eq!(
        tals_on_the_page(CampaignPageCommand::MoveInSeating(
            &daisy_walker::CODE,
            Direction::Earlier
        )),
        no_neighbour(daisy_walker::CODE)
    );
    assert_eq!(
        tals_on_the_page(CampaignPageCommand::MoveInSeating(
            &roland_banks::CODE,
            Direction::Later
        )),
        no_neighbour(roland_banks::CODE)
    );
}

#[test]
fn moving_or_starring_an_investigator_the_campaign_lacks_is_not_possible_now() {
    let not_seated = || {
        page_refusal(
            CampaignPageRefusal::NotSeated {
                investigator: wendy_adams::CODE,
            },
            RefusalKind::NotNow,
        )
    };
    assert_eq!(
        tals_on_the_page(CampaignPageCommand::MoveInSeating(
            &wendy_adams::CODE,
            Direction::Later
        )),
        not_seated()
    );
    assert_eq!(
        tals_on_the_page(CampaignPageCommand::SetLead(&wendy_adams::CODE)),
        not_seated()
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

/// What each of [`SENDERS`] is told of a lobby command once the campaign
/// has begun.
fn begun_for_each_member() -> [Result<(), (Refused, RefusalKind)>; 4] {
    [
        not_now(LobbyRefusal::Begun),
        not_now(LobbyRefusal::Begun),
        not_now(LobbyRefusal::Begun),
        lobby_non_member(),
    ]
}

#[test]
fn a_lobby_command_once_the_campaign_has_begun_is_not_possible_now() {
    let (membership, investigators, assigned) = (membership(), investigators(), assigned());
    for command in [
        pick(&agnes_baker::CODE),
        LobbyCommand::GiveUp(&daisy_walker::CODE),
        LobbyCommand::Leave,
        LobbyCommand::Remove(ALEX),
        LobbyCommand::BeginCampaign,
        LobbyCommand::SetReady {
            investigator: &daisy_walker::CODE,
            ready: true,
        },
    ] {
        assert_eq!(
            verdicts(
                on_the_page(&membership, &investigators),
                Command::Lobby(command)
            ),
            begun_for_each_member(),
            "{command:?} on the campaign page"
        );
    }
    assert_eq!(
        verdicts(
            playing(&membership, &assigned, false),
            Command::Lobby(pick(&agnes_baker::CODE)),
        ),
        begun_for_each_member()
    );
}

#[test]
fn a_campaign_page_command_in_the_lobby_or_during_a_game_is_not_possible_now() {
    let (membership, picks, assigned) = (membership(), picks(), assigned());
    let for_members = |refusal: CampaignPageRefusal| {
        let member = || page_refusal(refusal.clone(), RefusalKind::NotNow);
        [
            member(),
            member(),
            member(),
            page_refusal(CampaignPageRefusal::SenderNotAMember, RefusalKind::NotYours),
        ]
    };
    assert_eq!(
        verdicts(
            in_lobby(&membership, &picks),
            Command::CampaignPage(CampaignPageCommand::Start)
        ),
        for_members(CampaignPageRefusal::NotBegun)
    );
    assert_eq!(
        verdicts(
            playing(&membership, &assigned, false),
            Command::CampaignPage(CampaignPageCommand::Start)
        ),
        for_members(CampaignPageRefusal::Started)
    );
}

#[test]
fn a_reassignment_with_no_game_being_played_is_not_possible_now() {
    let (membership, picks, investigators) = (membership(), picks(), investigators());
    let reassign = Command::Reassign {
        investigator: DAISY_ID,
        to: ALEX,
    };
    let not_started = || Err((Refused::NotStarted, RefusalKind::NotNow));
    let expected = [
        not_started(),
        not_started(),
        not_started(),
        Err((
            Refused::Reassign(ReassignRefusal::SenderNotAMember),
            RefusalKind::NotYours,
        )),
    ];
    assert_eq!(verdicts(in_lobby(&membership, &picks), reassign), expected);
    assert_eq!(
        verdicts(on_the_page(&membership, &investigators), reassign),
        expected
    );
}

/// What Tal, the creator, is told of reassigning `investigator` to `to` in
/// the game of [`assigned`], finished or not.
fn tal_reassigns(
    investigator: InvestigatorId,
    to: AccountId,
    finished: bool,
) -> Result<(), (Refused, RefusalKind)> {
    let (membership, assigned) = (membership(), assigned());
    with_kind(check(
        playing(&membership, &assigned, finished),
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

/// [`investigators`], used, with Daisy changed by `change`.
fn with_daisy(change: impl FnOnce(&mut CampaignInvestigator)) -> Vec<CampaignInvestigator> {
    let mut investigators = fixtures::used(investigators());
    change(&mut investigators[0]);
    investigators
}

/// The verdicts of `command` sent to the campaign page of [`membership`] and
/// `investigators`.
fn on_a_page_with(
    investigators: &[CampaignInvestigator],
    command: CampaignPageCommand<'_>,
) -> Vec<Result<(), (Refused, RefusalKind)>> {
    let membership = membership();
    verdicts(
        on_the_page(&membership, investigators),
        Command::CampaignPage(command),
    )
}

/// What Tal, the creator, is told of `command` sent to the campaign page of
/// `membership` and `investigators`.
fn tal_on(
    membership: &Membership,
    investigators: &[CampaignInvestigator],
    command: CampaignPageCommand<'_>,
) -> Result<(), (Refused, RefusalKind)> {
    with_kind(check(
        on_the_page(membership, investigators),
        TAL,
        Command::CampaignPage(command),
    ))
}

/// The verdicts of a command about Daisy that her holder, Sam, and the
/// creator, Tal, may give.
fn daisys_holder_or_the_creator() -> [Result<(), (Refused, RefusalKind)>; 4] {
    [
        Ok(()),
        Ok(()),
        page_refusal(
            CampaignPageRefusal::NotHolder {
                investigator: daisy_walker::CODE,
            },
            RefusalKind::NotYours,
        ),
        page_refusal(CampaignPageRefusal::SenderNotAMember, RefusalKind::NotYours),
    ]
}

fn not_now_on_the_page(refusal: CampaignPageRefusal) -> Result<(), (Refused, RefusalKind)> {
    page_refusal(refusal, RefusalKind::NotNow)
}

#[test]
fn the_holder_or_the_creator_may_sit_a_used_investigator_out() {
    assert_eq!(
        on_a_page_with(
            &fixtures::used(investigators()),
            CampaignPageCommand::SitOut(&daisy_walker::CODE)
        ),
        daisys_holder_or_the_creator()
    );
}

#[test]
fn the_holder_or_the_creator_may_return_an_investigator_sitting_out() {
    assert_eq!(
        on_a_page_with(
            &with_daisy(|daisy| daisy.sitting_out = true),
            CampaignPageCommand::ReturnToPlay(&daisy_walker::CODE)
        ),
        daisys_holder_or_the_creator()
    );
}

#[test]
fn sitting_out_an_investigator_not_used_yet_is_not_possible_now() {
    let membership = membership();
    assert_eq!(
        tal_on(
            &membership,
            &investigators(),
            CampaignPageCommand::SitOut(&daisy_walker::CODE)
        ),
        not_now_on_the_page(CampaignPageRefusal::NotUsed {
            investigator: daisy_walker::CODE
        })
    );
}

#[test]
fn a_killed_or_insane_investigator_can_neither_sit_out_nor_return() {
    let membership = membership();
    for (fate, refusal) in [
        (
            InvestigatorFate::Killed,
            CampaignPageRefusal::Killed {
                investigator: daisy_walker::CODE,
            },
        ),
        (
            InvestigatorFate::Insane,
            CampaignPageRefusal::Insane {
                investigator: daisy_walker::CODE,
            },
        ),
    ] {
        for sitting_out in [false, true] {
            let investigators = with_daisy(|daisy| {
                daisy.fate = fate;
                daisy.sitting_out = sitting_out;
            });
            for command in [
                CampaignPageCommand::SitOut(&daisy_walker::CODE),
                CampaignPageCommand::ReturnToPlay(&daisy_walker::CODE),
            ] {
                assert_eq!(
                    tal_on(&membership, &investigators, command),
                    not_now_on_the_page(refusal.clone()),
                    "{fate:?}, sitting out: {sitting_out}, {command:?}"
                );
            }
        }
    }
}

#[test]
fn a_living_investigators_deck_is_updated_whether_or_not_they_play_or_were_used() {
    let investigator = daisy_walker::CODE;
    let update = CampaignPageCommand::UpdateDeck(&investigator);
    let sams = |investigators: &[CampaignInvestigator]| {
        on_a_page_with(investigators, update).swap_remove(1)
    };
    assert_eq!(sams(&investigators()), Ok(()), "not used yet");
    assert_eq!(sams(&with_daisy(|_| ())), Ok(()), "playing");
    assert_eq!(
        sams(&with_daisy(|daisy| daisy.sitting_out = true)),
        Ok(()),
        "sitting out"
    );
    assert_eq!(
        sams(&with_daisy(|daisy| daisy.fate = InvestigatorFate::Killed)),
        not_now_on_the_page(CampaignPageRefusal::Killed {
            investigator: investigator.clone()
        })
    );
    assert_eq!(
        sams(&with_daisy(|daisy| daisy.fate = InvestigatorFate::Insane)),
        not_now_on_the_page(CampaignPageRefusal::Insane {
            investigator: investigator.clone()
        })
    );
}

#[test]
fn sitting_out_twice_or_returning_one_playing_is_not_possible_now() {
    let membership = membership();
    assert_eq!(
        tal_on(
            &membership,
            &with_daisy(|daisy| daisy.sitting_out = true),
            CampaignPageCommand::SitOut(&daisy_walker::CODE)
        ),
        not_now_on_the_page(CampaignPageRefusal::SittingOut {
            investigator: daisy_walker::CODE
        })
    );
    assert_eq!(
        tal_on(
            &membership,
            &fixtures::used(investigators()),
            CampaignPageCommand::ReturnToPlay(&daisy_walker::CODE)
        ),
        not_now_on_the_page(CampaignPageRefusal::AlreadyPlaying {
            investigator: daisy_walker::CODE
        })
    );
}

#[test]
fn returning_a_fifth_investigator_to_play_is_not_possible_now() {
    let membership = membership();
    let mut five = fixtures::used(
        [
            picks(),
            vec![
                fixtures::pick(agnes_baker::CODE, SAM),
                fixtures::pick(skids_otoole::CODE, SAM),
                fixtures::pick(wendy_adams::CODE, TAL),
            ],
        ]
        .into_iter()
        .flat_map(fixtures::seated)
        .collect(),
    );
    five[4].sitting_out = true;
    assert_eq!(
        tal_on(
            &membership,
            &five,
            CampaignPageCommand::ReturnToPlay(&wendy_adams::CODE)
        ),
        not_now_on_the_page(CampaignPageRefusal::Full)
    );
    five[0].sitting_out = true;
    assert_eq!(
        tal_on(
            &membership,
            &five,
            CampaignPageCommand::ReturnToPlay(&wendy_adams::CODE)
        ),
        Ok(()),
        "with Daisy sitting out, four play once Wendy returns"
    );
}

/// decisions.md 4: Return is refused while the holder isn't a member, until
/// the investigator is handed to one.
#[test]
fn returning_an_investigator_whose_holder_has_left_is_not_possible_now() {
    let without_sam = fixtures::membership(TAL, &[(TAL, "Tal"), (ALEX, "Alex")]);
    assert_eq!(
        tal_on(
            &without_sam,
            &with_daisy(|daisy| daisy.sitting_out = true),
            CampaignPageCommand::ReturnToPlay(&daisy_walker::CODE)
        ),
        not_now_on_the_page(CampaignPageRefusal::HolderLeft {
            investigator: daisy_walker::CODE
        })
    );
}

#[test]
fn the_lead_and_the_ready_mark_are_only_for_an_investigator_playing() {
    let membership = membership();
    let sitting_out = with_daisy(|daisy| daisy.sitting_out = true);
    let killed = with_daisy(|daisy| daisy.fate = InvestigatorFate::Killed);
    let daisy = || daisy_walker::CODE;
    assert_eq!(
        tal_on(
            &membership,
            &sitting_out,
            CampaignPageCommand::SetLead(&daisy_walker::CODE)
        ),
        not_now_on_the_page(CampaignPageRefusal::SittingOut {
            investigator: daisy()
        })
    );
    assert_eq!(
        tal_on(
            &membership,
            &killed,
            CampaignPageCommand::SetLead(&daisy_walker::CODE)
        ),
        not_now_on_the_page(CampaignPageRefusal::Killed {
            investigator: daisy()
        })
    );
    let sams = |investigators: &[CampaignInvestigator]| {
        with_kind(check(
            on_the_page(&membership, investigators),
            SAM,
            Command::CampaignPage(CampaignPageCommand::SetReady {
                investigator: &daisy_walker::CODE,
                ready: true,
            }),
        ))
    };
    assert_eq!(
        sams(&sitting_out),
        not_now_on_the_page(CampaignPageRefusal::SittingOut {
            investigator: daisy()
        })
    );
}

#[test]
fn starting_with_nobody_playing_is_not_possible_now() {
    let mut investigators = fixtures::used(investigators());
    investigators[0].sitting_out = true;
    investigators[1].fate = InvestigatorFate::Killed;
    assert_eq!(
        tal_starts(&investigators, true),
        not_now_on_the_page(CampaignPageRefusal::NobodyPlaying)
    );
}

#[test]
fn start_waits_only_for_the_investigators_playing() {
    let mut investigators = fixtures::used(fixtures::seated(unready_picks()));
    investigators[0].sitting_out = true;
    assert_eq!(
        start_waits(&investigators, &[], true),
        [CampaignPageRefusal::NotReady {
            investigators: vec![roland_banks::CODE]
        }]
    );
    investigators[1].ready = true;
    assert_eq!(start_waits(&investigators, &[], true), []);
    investigators[1].fate = InvestigatorFate::Insane;
    assert_eq!(
        start_waits(&investigators, &[], false),
        [
            CampaignPageRefusal::NobodyPlaying,
            CampaignPageRefusal::NotBuilt
        ]
    );
}

#[test]
fn every_member_may_add_an_investigator_nobody_holds_and_a_non_member_may_not() {
    assert_eq!(
        on_a_page_with(
            &investigators(),
            CampaignPageCommand::AddInvestigator(&wendy_adams::CODE)
        ),
        [
            Ok(()),
            Ok(()),
            Ok(()),
            page_refusal(CampaignPageRefusal::SenderNotAMember, RefusalKind::NotYours)
        ]
    );
}

/// `glossary/Campaign_Play.md`: *"he or she must choose an investigator not
/// previously used during this campaign."* Used is refused before held, as
/// the more lasting reason.
#[test]
fn adding_an_investigator_already_used_or_held_is_not_possible_now() {
    let membership = membership();
    assert_eq!(
        tal_on(
            &membership,
            &fixtures::used(investigators()),
            CampaignPageCommand::AddInvestigator(&daisy_walker::CODE)
        ),
        not_now_on_the_page(CampaignPageRefusal::Used {
            investigator: daisy_walker::CODE
        })
    );
    assert_eq!(
        tal_on(
            &membership,
            &with_daisy(|daisy| daisy.fate = InvestigatorFate::Killed),
            CampaignPageCommand::AddInvestigator(&daisy_walker::CODE)
        ),
        not_now_on_the_page(CampaignPageRefusal::Used {
            investigator: daisy_walker::CODE
        }),
        "a killed investigator was used"
    );
    assert_eq!(
        tal_on(
            &membership,
            &investigators(),
            CampaignPageCommand::AddInvestigator(&daisy_walker::CODE)
        ),
        not_now_on_the_page(CampaignPageRefusal::Taken {
            investigator: daisy_walker::CODE,
            by: SAM
        })
    );
}

#[test]
fn adding_a_fifth_investigator_playing_is_not_possible_now() {
    let membership = membership();
    let mut four = fixtures::used(
        [
            picks(),
            vec![
                fixtures::pick(agnes_baker::CODE, SAM),
                fixtures::pick(skids_otoole::CODE, SAM),
            ],
        ]
        .into_iter()
        .flat_map(fixtures::seated)
        .collect(),
    );
    assert_eq!(
        tal_on(
            &membership,
            &four,
            CampaignPageCommand::AddInvestigator(&wendy_adams::CODE)
        ),
        not_now_on_the_page(CampaignPageRefusal::Full)
    );
    four[0].fate = InvestigatorFate::Killed;
    assert_eq!(
        tal_on(
            &membership,
            &four,
            CampaignPageCommand::AddInvestigator(&wendy_adams::CODE)
        ),
        Ok(()),
        "with Daisy killed, three play"
    );
}

#[test]
fn the_holder_or_the_creator_may_remove_an_investigator_not_used_yet() {
    assert_eq!(
        on_a_page_with(
            &investigators(),
            CampaignPageCommand::RemoveInvestigator(&daisy_walker::CODE)
        ),
        daisys_holder_or_the_creator()
    );
}

#[test]
fn removing_a_used_investigator_or_one_the_campaign_lacks_is_not_possible_now() {
    let membership = membership();
    assert_eq!(
        tal_on(
            &membership,
            &fixtures::used(investigators()),
            CampaignPageCommand::RemoveInvestigator(&daisy_walker::CODE)
        ),
        not_now_on_the_page(CampaignPageRefusal::Used {
            investigator: daisy_walker::CODE
        })
    );
    assert_eq!(
        tal_on(
            &membership,
            &investigators(),
            CampaignPageCommand::RemoveInvestigator(&wendy_adams::CODE)
        ),
        not_now_on_the_page(CampaignPageRefusal::NotSeated {
            investigator: wendy_adams::CODE
        })
    );
}

/// Between scenarios, as mid-game, the creator or the holder hands
/// an investigator to any member.
#[test]
fn the_holder_or_the_creator_may_hand_an_investigator_to_another_member() {
    assert_eq!(
        on_a_page_with(
            &fixtures::used(investigators()),
            CampaignPageCommand::HandOver {
                investigator: &daisy_walker::CODE,
                to: ALEX
            }
        ),
        daisys_holder_or_the_creator()
    );
    assert_eq!(
        on_a_page_with(
            &investigators(),
            CampaignPageCommand::HandOver {
                investigator: &daisy_walker::CODE,
                to: ALEX
            }
        ),
        daisys_holder_or_the_creator(),
        "one not used yet too"
    );
}

#[test]
fn handing_an_investigator_to_their_holder_or_a_non_member_is_not_possible_now() {
    let membership = membership();
    assert_eq!(
        tal_on(
            &membership,
            &investigators(),
            CampaignPageCommand::HandOver {
                investigator: &daisy_walker::CODE,
                to: SAM
            }
        ),
        not_now_on_the_page(CampaignPageRefusal::AlreadyHolds {
            investigator: daisy_walker::CODE
        })
    );
    assert_eq!(
        tal_on(
            &membership,
            &investigators(),
            CampaignPageCommand::HandOver {
                investigator: &daisy_walker::CODE,
                to: JO
            }
        ),
        not_now_on_the_page(CampaignPageRefusal::NotAMember)
    );
    assert_eq!(
        tal_on(
            &membership,
            &investigators(),
            CampaignPageCommand::HandOver {
                investigator: &wendy_adams::CODE,
                to: ALEX
            }
        ),
        not_now_on_the_page(CampaignPageRefusal::NotSeated {
            investigator: wendy_adams::CODE
        })
    );
}

/// The holder of an investigator who has left can't give it to
/// anyone, but the creator can, which is how it returns.
#[test]
fn the_creator_may_hand_on_an_investigator_whose_holder_has_left() {
    let without_sam = fixtures::membership(TAL, &[(TAL, "Tal"), (ALEX, "Alex")]);
    assert_eq!(
        tal_on(
            &without_sam,
            &with_daisy(|daisy| daisy.sitting_out = true),
            CampaignPageCommand::HandOver {
                investigator: &daisy_walker::CODE,
                to: ALEX
            }
        ),
        Ok(())
    );
}

/// A campaign never loses its creator.
#[test]
fn every_member_but_the_creator_may_leave_the_campaign() {
    assert_eq!(
        on_the_campaign_page(CampaignPageCommand::Leave),
        [
            page_refusal(CampaignPageRefusal::CreatorStays, RefusalKind::NotYours),
            Ok(()),
            Ok(()),
            page_refusal(CampaignPageRefusal::SenderNotAMember, RefusalKind::NotYours)
        ]
    );
}

#[test]
fn only_the_creator_may_remove_a_member_from_the_campaign() {
    assert_eq!(
        on_the_campaign_page(CampaignPageCommand::RemoveMember(ALEX)),
        creator_only_on_the_page()
    );
    let membership = membership();
    assert_eq!(
        tal_on(
            &membership,
            &investigators(),
            CampaignPageCommand::RemoveMember(TAL)
        ),
        page_refusal(CampaignPageRefusal::CreatorStays, RefusalKind::NotYours)
    );
    assert_eq!(
        tal_on(
            &membership,
            &investigators(),
            CampaignPageCommand::RemoveMember(JO)
        ),
        not_now_on_the_page(CampaignPageRefusal::NotAMember)
    );
}

/// The creator hands the role to another member.
#[test]
fn only_the_creator_may_hand_the_role_to_another_member() {
    assert_eq!(
        on_the_campaign_page(CampaignPageCommand::HandOverCreator(SAM)),
        creator_only_on_the_page()
    );
    let membership = membership();
    assert_eq!(
        tal_on(
            &membership,
            &investigators(),
            CampaignPageCommand::HandOverCreator(JO)
        ),
        not_now_on_the_page(CampaignPageRefusal::NotAMember)
    );
    assert_eq!(
        tal_on(
            &membership,
            &investigators(),
            CampaignPageCommand::HandOverCreator(TAL)
        ),
        not_now_on_the_page(CampaignPageRefusal::AlreadyCreator)
    );
}

#[test]
fn only_the_creator_may_end_the_campaign() {
    assert_eq!(
        on_a_page_with(
            &fixtures::used(investigators()),
            CampaignPageCommand::EndCampaign
        ),
        creator_only_on_the_page()
    );
}

#[test]
fn ending_the_campaign_before_its_first_start_is_not_possible_now() {
    let membership = membership();
    assert_eq!(
        tal_on(
            &membership,
            &investigators(),
            CampaignPageCommand::EndCampaign
        ),
        not_now_on_the_page(CampaignPageRefusal::NotStartedYet)
    );
}

#[test]
fn every_command_to_an_ended_campaign_is_not_possible_now_for_every_member() {
    let membership = membership();
    let investigators = fixtures::used(investigators());
    let ended = Standing {
        membership: &membership,
        stage: Stage::CampaignPage {
            investigators: &investigators,
            scenario_built: true,
            offers: &[],
            ended: true,
        },
    };
    let ended_for_every_member = [
        not_now_on_the_page(CampaignPageRefusal::Ended),
        not_now_on_the_page(CampaignPageRefusal::Ended),
        not_now_on_the_page(CampaignPageRefusal::Ended),
        page_refusal(CampaignPageRefusal::SenderNotAMember, RefusalKind::NotYours),
    ];
    for command in [
        CampaignPageCommand::MoveInSeating(&daisy_walker::CODE, Direction::Later),
        CampaignPageCommand::SetLead(&roland_banks::CODE),
        CampaignPageCommand::SetReady {
            investigator: &daisy_walker::CODE,
            ready: false,
        },
        CampaignPageCommand::SitOut(&daisy_walker::CODE),
        CampaignPageCommand::ReturnToPlay(&daisy_walker::CODE),
        CampaignPageCommand::AddInvestigator(&wendy_adams::CODE),
        CampaignPageCommand::RemoveInvestigator(&daisy_walker::CODE),
        CampaignPageCommand::HandOver {
            investigator: &daisy_walker::CODE,
            to: ALEX,
        },
        CampaignPageCommand::Leave,
        CampaignPageCommand::RemoveMember(ALEX),
        CampaignPageCommand::HandOverCreator(SAM),
        CampaignPageCommand::Start,
        CampaignPageCommand::AnswerOffer {
            offer: 0,
            answer: &OfferAnswer::Declined,
        },
        CampaignPageCommand::EndCampaign,
    ] {
        assert_eq!(
            verdicts(ended, Command::CampaignPage(command)),
            ended_for_every_member,
            "{command:?}"
        );
    }
}

/// On the campaign page, with `investigators`, `offers` and a next scenario
/// that is built.
fn offering<'a>(
    membership: &'a Membership,
    investigators: &'a [CampaignInvestigator],
    offers: &'a [AskedOffer],
) -> Standing<'a> {
    Standing {
        membership,
        stage: Stage::CampaignPage {
            investigators,
            offers,
            scenario_built: true,
            ended: false,
        },
    }
}

/// The verdicts of answering offer 0 with `answer`, on the page of
/// `investigators` asking `offers`.
fn answering(
    investigators: &[CampaignInvestigator],
    offers: &[AskedOffer],
    answer: &OfferAnswer,
) -> Vec<Result<(), (Refused, RefusalKind)>> {
    let membership = membership();
    verdicts(
        offering(&membership, investigators, offers),
        Command::CampaignPage(CampaignPageCommand::AnswerOffer { offer: 0, answer }),
    )
}

fn accepted(investigator: CardCode) -> OfferAnswer {
    OfferAnswer::Accepted { investigator }
}

/// [`investigators`], used, and Alex's Wendy, added since and not used.
fn with_wendy_added() -> Vec<CampaignInvestigator> {
    let mut investigators = fixtures::used(investigators());
    investigators.extend(fixtures::seated(vec![fixtures::pick(
        wendy_adams::CODE,
        ALEX,
    )]));
    investigators
}

/// The guide's no resolution and Resolution 1: *"The lead investigator earns
/// the Lita Chantler card and may include it in his or her deck."* The
/// investigator's holder answers, not the creator.
#[test]
fn only_the_holder_of_the_investigator_named_answers_their_offer() {
    let offers = [fixtures::lita_offered(Some(daisy_walker::CODE), None)];
    let not_holder = || {
        page_refusal(
            CampaignPageRefusal::NotHolder {
                investigator: daisy_walker::CODE,
            },
            RefusalKind::NotYours,
        )
    };
    for answer in [accepted(daisy_walker::CODE), OfferAnswer::Declined] {
        assert_eq!(
            answering(&fixtures::used(investigators()), &offers, &answer),
            [
                not_holder(),
                Ok(()),
                not_holder(),
                page_refusal(CampaignPageRefusal::SenderNotAMember, RefusalKind::NotYours)
            ]
        );
    }
}

/// The guide's Resolution 3: *"If the lead investigator was killed, choose an
/// investigator to earn the Lita Chantler card."* The creator enters the
/// choice: a living investigator of the campaign, or nobody.
#[test]
fn only_the_creator_answers_an_offer_naming_nobody() {
    let offers = [fixtures::lita_offered(None, None)];
    for answer in [accepted(wendy_adams::CODE), OfferAnswer::Declined] {
        assert_eq!(
            answering(&with_wendy_added(), &offers, &answer),
            creator_only_on_the_page()
        );
    }
}

/// Used or not, playing, sitting out, or with a holder who has left: the guide
/// prints no limit on who is chosen.
#[test]
fn an_offer_naming_nobody_goes_to_any_living_investigator_of_the_campaign() {
    let offers = [fixtures::lita_offered(None, None)];
    let without_sam = fixtures::membership(TAL, &[(TAL, "Tal"), (ALEX, "Alex")]);
    let sitting_out = with_daisy(|daisy| daisy.sitting_out = true);
    for (membership, investigators, daisy_is) in [
        (membership(), with_daisy(|_| ()), "playing"),
        (membership(), sitting_out.clone(), "sitting out"),
        (without_sam, sitting_out, "sitting out, her holder gone"),
    ] {
        assert_eq!(
            with_kind(check(
                offering(&membership, &investigators, &offers),
                TAL,
                Command::CampaignPage(CampaignPageCommand::AnswerOffer {
                    offer: 0,
                    answer: &accepted(daisy_walker::CODE),
                }),
            )),
            Ok(()),
            "Daisy is used, and {daisy_is}"
        );
    }
}

#[test]
fn an_offer_naming_nobody_goes_to_no_investigator_killed_insane_or_not_in_the_campaign() {
    let offers = [fixtures::lita_offered(None, None)];
    let tal = |investigators: &[CampaignInvestigator], investigator| {
        answering(investigators, &offers, &accepted(investigator)).swap_remove(0)
    };
    assert_eq!(
        tal(
            &with_daisy(|daisy| daisy.fate = InvestigatorFate::Killed),
            daisy_walker::CODE
        ),
        not_now_on_the_page(CampaignPageRefusal::Killed {
            investigator: daisy_walker::CODE
        })
    );
    assert_eq!(
        tal(
            &with_daisy(|daisy| daisy.fate = InvestigatorFate::Insane),
            daisy_walker::CODE
        ),
        not_now_on_the_page(CampaignPageRefusal::Insane {
            investigator: daisy_walker::CODE
        })
    );
    assert_eq!(
        tal(&with_daisy(|_| ()), agnes_baker::CODE),
        not_now_on_the_page(CampaignPageRefusal::NotSeated {
            investigator: agnes_baker::CODE
        })
    );
}

#[test]
fn accepting_an_offer_for_another_investigator_or_answering_none_is_not_possible_now() {
    let offers = [fixtures::lita_offered(Some(daisy_walker::CODE), None)];
    assert_eq!(
        answering(
            &fixtures::used(investigators()),
            &offers,
            &accepted(roland_banks::CODE)
        )[1],
        not_now_on_the_page(CampaignPageRefusal::NotOffered {
            investigator: roland_banks::CODE
        })
    );
    assert_eq!(
        answering(
            &fixtures::used(investigators()),
            &[],
            &OfferAnswer::Declined
        )[1],
        not_now_on_the_page(CampaignPageRefusal::NoSuchOffer { offer: 0 }),
        "an offer not asked, or no offer at all"
    );
}

#[test]
fn start_waits_for_every_offer_to_be_answered_after_the_ready_marks() {
    let unready = fixtures::used(fixtures::seated(unready_picks()));
    let offers = [
        fixtures::lita_offered(Some(daisy_walker::CODE), None),
        AskedOffer {
            offer: 1,
            ..fixtures::lita_offered(None, Some(OfferAnswer::Declined))
        },
    ];
    assert_eq!(
        start_waits(&unready, &offers, false),
        [
            CampaignPageRefusal::NotReady {
                investigators: vec![daisy_walker::CODE, roland_banks::CODE]
            },
            CampaignPageRefusal::OfferUnanswered {
                card: lita_chantler::CODE,
                investigator: Some(daisy_walker::CODE),
            },
            CampaignPageRefusal::NotBuilt
        ]
    );
    let membership = membership();
    let ready = fixtures::used(investigators());
    assert_eq!(
        with_kind(check(
            offering(&membership, &ready, &offers),
            TAL,
            Command::CampaignPage(CampaignPageCommand::Start),
        )),
        not_now_on_the_page(CampaignPageRefusal::OfferUnanswered {
            card: lita_chantler::CODE,
            investigator: Some(daisy_walker::CODE),
        })
    );
    let answered = [fixtures::lita_offered(
        Some(daisy_walker::CODE),
        Some(accepted(daisy_walker::CODE)),
    )];
    assert_eq!(start_waits(&ready, &answered, true), []);
}

/// An abandon's refusal, with its kind.
fn abandon_refusal(
    refusal: AbandonRefusal,
    kind: RefusalKind,
) -> Result<(), (Refused, RefusalKind)> {
    Err((Refused::Abandon(refusal), kind))
}

#[test]
fn only_the_creator_may_abandon_an_unfinished_game_resumable_or_not() {
    let membership = membership();
    let assigned = assigned();
    let not_creator = || abandon_refusal(AbandonRefusal::NotCreator, RefusalKind::NotYours);

    for standing in [
        playing(&membership, &assigned, false),
        unresumable(&membership),
    ] {
        assert_eq!(
            verdicts(standing, Command::Abandon),
            [
                Ok(()),
                not_creator(),
                not_creator(),
                abandon_refusal(AbandonRefusal::SenderNotAMember, RefusalKind::NotYours),
            ],
            "{standing:?}"
        );
    }
}

#[test]
fn abandoning_with_no_unfinished_game_is_not_possible_now() {
    let membership = membership();
    let (picks, investigators, assigned) = (picks(), investigators(), assigned());

    for standing in [
        in_lobby(&membership, &picks),
        on_the_page(&membership, &investigators),
        playing(&membership, &assigned, true),
    ] {
        assert_eq!(
            with_kind(check(standing, TAL, Command::Abandon)),
            abandon_refusal(AbandonRefusal::NoUnfinishedGame, RefusalKind::NotNow),
            "{standing:?}"
        );
    }
}

/// A rollback could bring the game back to a page that had changed, so the
/// page takes no command, as while a game is being played.
#[test]
fn every_other_command_is_refused_while_the_game_is_unresumable() {
    let membership = membership();
    let standing = unresumable(&membership);

    for command in [
        CampaignPageCommand::SetReady {
            investigator: &roland_banks::CODE,
            ready: false,
        },
        CampaignPageCommand::HandOverCreator(SAM),
        CampaignPageCommand::Start,
        CampaignPageCommand::EndCampaign,
    ] {
        assert_eq!(
            check(standing, TAL, Command::CampaignPage(command)),
            Err(Refused::CampaignPage(CampaignPageRefusal::Started)),
            "{command:?}"
        );
    }
    assert_eq!(
        check(standing, SAM, Command::Lobby(LobbyCommand::Leave)),
        Err(Refused::Lobby(LobbyRefusal::Begun))
    );
    let reassign = Command::Reassign {
        investigator: ROLAND_ID,
        to: SAM,
    };
    assert_eq!(check(standing, TAL, reassign), Err(Refused::NotStarted));
}
