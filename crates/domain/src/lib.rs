//! Deterministic business values, validation and project policy.

pub mod email;
pub mod error;
pub mod ids;
pub mod invitations;
pub mod names;
pub mod notifications;
pub mod projects;

pub use email::EmailAddress;
pub use error::Error;
pub use ids::{InvitationId, NotificationId, OrganizationId, ProjectId, SessionId, UserId};
pub use invitations::InvitationStatus;
pub use names::validate_name;
pub use notifications::{
    Notification, NotificationAudience, NotificationFilter, NotificationPayload, NotificationState,
};
pub use projects::Project;
