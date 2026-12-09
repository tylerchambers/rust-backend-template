use crate::{Error, NotificationId, OrganizationId, UserId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationAudience {
    Organization,
    Mailbox,
    User(UserId),
}

impl NotificationAudience {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Organization => "organization",
            Self::Mailbox => "mailbox",
            Self::User(_) => "user",
        }
    }

    #[must_use]
    pub const fn recipient_user_id(self) -> Option<UserId> {
        match self {
            Self::Organization | Self::Mailbox => None,
            Self::User(user_id) => Some(user_id),
        }
    }

    /// Reconstruct an audience from its persisted discriminator and recipient.
    ///
    /// # Errors
    /// Returns `Unavailable` when the persisted values do not describe exactly
    /// one organization-wide, mailbox-directed, or user-directed audience.
    pub fn resolve(audience: &str, recipient: Option<UserId>) -> Result<Self, Error> {
        match (audience, recipient) {
            ("organization", None) => Ok(Self::Organization),
            ("mailbox", None) => Ok(Self::Mailbox),
            ("user", Some(user_id)) => Ok(Self::User(user_id)),
            _ => Err(Error::Unavailable),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InvitationOutcome {
    Accepted,
    Declined,
}

impl InvitationOutcome {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Declined => "declined",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationPayload {
    ProjectCreated {
        project_name: String,
    },
    InvitationReceived {
        inviter_name: String,
        outcome: Option<InvitationOutcome>,
    },
    InvitationAccepted {
        invitee_email: String,
        is_admin: bool,
    },
}

impl NotificationPayload {
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::ProjectCreated { .. } => "project.created",
            Self::InvitationReceived { .. } => "invitation.received",
            Self::InvitationAccepted { .. } => "invitation.accepted",
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> serde_json::Value {
        match self {
            Self::ProjectCreated { project_name } => {
                serde_json::json!({ "project_name": project_name })
            }
            Self::InvitationReceived {
                inviter_name,
                outcome,
            } => {
                let mut snapshot = serde_json::json!({ "inviter_name": inviter_name });
                if let Some(outcome) = outcome {
                    snapshot["outcome"] = serde_json::json!(outcome);
                }
                snapshot
            }
            Self::InvitationAccepted {
                invitee_email,
                is_admin,
            } => serde_json::json!({
                "invitee_email": invitee_email,
                "is_admin": is_admin,
            }),
        }
    }

    /// Restore a payload from its persisted kind and JSON object.
    ///
    /// # Errors
    /// Returns `Unavailable` for an unknown kind or malformed payload object.
    pub fn from_snapshot(kind: &str, value: serde_json::Value) -> Result<Self, Error> {
        match kind {
            "project.created" => {
                let snapshot: ProjectCreatedSnapshot =
                    serde_json::from_value(value).map_err(|_| Error::Unavailable)?;
                Ok(Self::ProjectCreated {
                    project_name: snapshot.project_name,
                })
            }
            "invitation.received" => {
                let snapshot: InvitationReceivedSnapshot =
                    serde_json::from_value(value).map_err(|_| Error::Unavailable)?;
                Ok(Self::InvitationReceived {
                    inviter_name: snapshot.inviter_name,
                    outcome: snapshot.outcome,
                })
            }
            "invitation.accepted" => {
                let snapshot: InvitationAcceptedSnapshot =
                    serde_json::from_value(value).map_err(|_| Error::Unavailable)?;
                Ok(Self::InvitationAccepted {
                    invitee_email: snapshot.invitee_email,
                    is_admin: snapshot.is_admin,
                })
            }
            _ => Err(Error::Unavailable),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectCreatedSnapshot {
    project_name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InvitationReceivedSnapshot {
    inviter_name: String,
    outcome: Option<InvitationOutcome>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InvitationAcceptedSnapshot {
    invitee_email: String,
    is_admin: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationFilter {
    Active,
    Dismissed,
    All,
}

impl NotificationFilter {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Dismissed => "dismissed",
            Self::All => "all",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationState {
    Unread,
    Read,
    Dismissed,
}

impl NotificationState {
    #[must_use]
    pub const fn resolve(read: bool, dismissed: bool) -> Self {
        if dismissed {
            Self::Dismissed
        } else if read {
            Self::Read
        } else {
            Self::Unread
        }
    }

    #[must_use]
    pub const fn is_visible(self) -> bool {
        !matches!(self, Self::Dismissed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub id: NotificationId,
    pub organization_id: OrganizationId,
    pub audience: NotificationAudience,
    pub actor_id: UserId,
    pub subject_id: Uuid,
    pub payload: NotificationPayload,
    pub occurred_at: jiff::Timestamp,
}

impl Notification {
    #[must_use]
    pub fn dedupe_key(&self) -> String {
        match (self.audience, &self.payload) {
            // A response changes who can see the original mailbox event, not its identity.
            (NotificationAudience::Mailbox, _)
            | (_, NotificationPayload::InvitationReceived { .. }) => {
                format!("{}:{}:mailbox", self.payload.kind(), self.subject_id)
            }
            (NotificationAudience::Organization, _) => format!(
                "{}:{}:organization:{}",
                self.payload.kind(),
                self.subject_id,
                self.organization_id
            ),
            (NotificationAudience::User(user), _) => {
                format!("{}:{}:user:{}", self.payload.kind(), self.subject_id, user)
            }
        }
    }

    #[must_use]
    pub const fn new(
        id: NotificationId,
        organization_id: OrganizationId,
        audience: NotificationAudience,
        actor_id: UserId,
        subject_id: Uuid,
        payload: NotificationPayload,
        occurred_at: jiff::Timestamp,
    ) -> Self {
        Self {
            id,
            organization_id,
            audience,
            actor_id,
            subject_id,
            payload,
            occurred_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{InvitationOutcome, NotificationPayload, NotificationState};
    use crate::Error;
    use serde_json::json;

    #[test]
    fn state_maps_every_flag_combination_with_dismissal_precedence() {
        for (read, dismissed, state, visible) in [
            (false, false, NotificationState::Unread, true),
            (true, false, NotificationState::Read, true),
            (false, true, NotificationState::Dismissed, false),
            (true, true, NotificationState::Dismissed, false),
        ] {
            let resolved = NotificationState::resolve(read, dismissed);
            assert_eq!(resolved, state);
            assert_eq!(resolved.is_visible(), visible);
        }
    }

    #[test]
    fn payload_snapshots_round_trip() {
        for payload in [
            NotificationPayload::ProjectCreated {
                project_name: "Apollo".into(),
            },
            NotificationPayload::InvitationReceived {
                inviter_name: "sender@example.test".into(),
                outcome: None,
            },
            NotificationPayload::InvitationReceived {
                inviter_name: "sender@example.test".into(),
                outcome: Some(InvitationOutcome::Declined),
            },
            NotificationPayload::InvitationAccepted {
                invitee_email: "invitee@example.test".into(),
                is_admin: true,
            },
        ] {
            assert_eq!(
                NotificationPayload::from_snapshot(payload.kind(), payload.snapshot()),
                Ok(payload)
            );
        }
    }

    #[test]
    fn malformed_payload_snapshots_are_unavailable() {
        for (kind, value) in [
            ("project.created", json!(null)),
            ("project.created", json!({})),
            ("project.created", json!({ "project_name": 42 })),
            (
                "project.created",
                json!({ "project_name": "Apollo", "unexpected": true }),
            ),
            (
                "invitation.accepted",
                json!({ "invitee_email": "invitee@example.test" }),
            ),
            (
                "invitation.accepted",
                json!({ "invitee_email": "invitee@example.test", "is_admin": "yes" }),
            ),
            ("unknown", json!({})),
        ] {
            assert!(matches!(
                NotificationPayload::from_snapshot(kind, value),
                Err(Error::Unavailable)
            ));
        }
    }
}
