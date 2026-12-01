use domain::{Error, InvitationStatus};

#[test]
fn invitation_status_resolves_valid_states_and_rejects_impossible_overlap() {
    let cases = [
        (false, false, false, false, Ok(InvitationStatus::Pending)),
        (false, false, false, true, Ok(InvitationStatus::Expired)),
        (true, false, false, false, Ok(InvitationStatus::Accepted)),
        (true, false, false, true, Ok(InvitationStatus::Accepted)),
        (false, true, false, false, Ok(InvitationStatus::Revoked)),
        (false, true, false, true, Ok(InvitationStatus::Revoked)),
        (false, false, true, false, Ok(InvitationStatus::Declined)),
        (false, false, true, true, Ok(InvitationStatus::Declined)),
        (true, true, false, false, Err(Error::Unavailable)),
        (true, false, true, false, Err(Error::Unavailable)),
        (false, true, true, true, Err(Error::Unavailable)),
        (true, true, true, true, Err(Error::Unavailable)),
    ];

    for (accepted, revoked, declined, expired, expected) in cases {
        assert_eq!(
            InvitationStatus::resolve(accepted, revoked, declined, expired),
            expected,
            "accepted={accepted}, revoked={revoked}, declined={declined}, expired={expired}"
        );
    }

    assert!(!InvitationStatus::Pending.is_terminal());
    assert!(InvitationStatus::Pending.can_transition());
    for terminal in [
        InvitationStatus::Accepted,
        InvitationStatus::Revoked,
        InvitationStatus::Declined,
        InvitationStatus::Expired,
    ] {
        assert!(terminal.is_terminal());
        assert!(!terminal.can_transition());
    }
}
