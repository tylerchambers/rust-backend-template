use crate::Error;

/// Observable lifecycle state of an organization invitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvitationStatus {
    Pending,
    Accepted,
    Revoked,
    Expired,
}

impl InvitationStatus {
    /// Derive the lifecycle state from persisted outcome flags and whether
    /// authoritative database time has reached `expires_at`.
    ///
    /// # Errors
    /// Returns `Unavailable` if persisted data violates the mutually exclusive
    /// terminal-state invariant (`accepted && revoked`).
    pub const fn resolve(accepted: bool, revoked: bool, expired: bool) -> Result<Self, Error> {
        match (accepted, revoked, expired) {
            (true, true, _) => Err(Error::Unavailable),
            (true, false, _) => Ok(Self::Accepted),
            (false, true, _) => Ok(Self::Revoked),
            (false, false, true) => Ok(Self::Expired),
            (false, false, false) => Ok(Self::Pending),
        }
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        !matches!(self, Self::Pending)
    }

    /// Whether an invitation in this state may transition to `Accepted`,
    /// `Revoked`, or receive a refreshed delivery token.
    #[must_use]
    pub const fn can_transition(self) -> bool {
        matches!(self, Self::Pending)
    }
}
