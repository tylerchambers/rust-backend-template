use domain::{Error, InvitationStatus};

#[test]
fn invitation_status_resolves_valid_states_and_rejects_impossible_overlap() {
    let cases = [
        (false, false, false, Ok(InvitationStatus::Pending)),
        (false, false, true, Ok(InvitationStatus::Expired)),
        (true, false, false, Ok(InvitationStatus::Accepted)),
        (true, false, true, Ok(InvitationStatus::Accepted)),
        (false, true, false, Ok(InvitationStatus::Revoked)),
        (false, true, true, Ok(InvitationStatus::Revoked)),
        (true, true, false, Err(Error::Unavailable)),
        (true, true, true, Err(Error::Unavailable)),
    ];

    for (accepted, revoked, expired, expected) in cases {
        assert_eq!(
            InvitationStatus::resolve(accepted, revoked, expired),
            expected,
            "accepted={accepted}, revoked={revoked}, expired={expired}"
        );
    }

    assert!(!InvitationStatus::Pending.is_terminal());
    assert!(InvitationStatus::Pending.can_transition());
    for terminal in [
        InvitationStatus::Accepted,
        InvitationStatus::Revoked,
        InvitationStatus::Expired,
    ] {
        assert!(terminal.is_terminal());
        assert!(!terminal.can_transition());
    }
}
