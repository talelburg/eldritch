use super::*;

#[test]
fn a_created_game_with_its_id_is_created() {
    let campaign_id = CampaignId::new("0b6f3f9e-2d1c-4e7a-9c3b-5a8d7e6f1a2b");
    assert_eq!(
        CreateAnswer::from_response(Some(201), Some(campaign_id.clone())),
        CreateAnswer::Created(campaign_id)
    );
}

#[test]
fn a_401_is_unauthorized() {
    assert_eq!(
        CreateAnswer::from_response(Some(401), None),
        CreateAnswer::Unauthorized
    );
}

#[test]
fn another_status_is_failed_whatever_its_body() {
    let campaign_id = CampaignId::new("0b6f3f9e-2d1c-4e7a-9c3b-5a8d7e6f1a2b");
    for status in [500, 503, 404, 302] {
        assert_eq!(
            CreateAnswer::from_response(Some(status), Some(campaign_id.clone())),
            CreateAnswer::Failed,
            "status {status}"
        );
        assert_eq!(
            CreateAnswer::from_response(Some(status), None),
            CreateAnswer::Failed,
            "status {status}"
        );
    }
}

#[test]
fn a_success_whose_body_does_not_decode_is_failed() {
    assert_eq!(
        CreateAnswer::from_response(Some(201), None),
        CreateAnswer::Failed
    );
}

#[test]
fn no_response_is_failed() {
    assert_eq!(
        CreateAnswer::from_response(None, None),
        CreateAnswer::Failed
    );
}
