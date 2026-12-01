use crate::Error;

/// Observable lifecycle state of an organization invitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvitationStatus {
    Pending,
    Accepted,
    Revoked,
    Declined,
    Expired,
}

impl InvitationStatus {
    /// Derive the lifecycle state from persisted outcome flags and whether
    /// authoritative database time has reached `expires_at`.
    ///
    /// # Errors
    /// Returns `Unavailable` if persisted data violates the mutually exclusive
    /// terminal-state invariant.
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "Maps independent database flags, including invalid combinations, into a closed state"
    )]
    pub const fn resolve(
        accepted: bool,
        revoked: bool,
        declined: bool,
        expired: bool,
    ) -> Result<Self, Error> {
        match (accepted, revoked, declined, expired) {
            (true, false, false, _) => Ok(Self::Accepted),
            (false, true, false, _) => Ok(Self::Revoked),
            (false, false, true, _) => Ok(Self::Declined),
            (false, false, false, true) => Ok(Self::Expired),
            (false, false, false, false) => Ok(Self::Pending),
            _ => Err(Error::Unavailable),
        }
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        !matches!(self, Self::Pending)
    }

    /// Whether an invitation in this state may transition to `Accepted`,
    /// `Revoked`, `Declined`, or receive a refreshed delivery token.
    #[must_use]
    pub const fn can_transition(self) -> bool {
        matches!(self, Self::Pending)
    }
}
