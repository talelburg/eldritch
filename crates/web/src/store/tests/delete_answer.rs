use super::*;

#[test]
fn a_204_to_a_delete_is_deleted() {
    assert_eq!(DeleteAnswer::from_status(Some(204)), DeleteAnswer::Deleted);
}

#[test]
fn a_404_to_a_delete_is_not_found() {
    assert_eq!(DeleteAnswer::from_status(Some(404)), DeleteAnswer::NotFound);
}

#[test]
fn a_401_to_a_delete_is_unauthorized() {
    assert_eq!(
        DeleteAnswer::from_status(Some(401)),
        DeleteAnswer::Unauthorized
    );
}

#[test]
fn another_status_to_a_delete_is_failed() {
    for status in [200, 403, 500, 503] {
        assert_eq!(
            DeleteAnswer::from_status(Some(status)),
            DeleteAnswer::Failed,
            "status {status}"
        );
    }
}

#[test]
fn no_response_to_a_delete_is_failed() {
    assert_eq!(DeleteAnswer::from_status(None), DeleteAnswer::Failed);
}
