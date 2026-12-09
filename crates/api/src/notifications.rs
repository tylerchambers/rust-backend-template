use crate::{
    authentication::actor,
    error::{ApiError, ErrorBody},
    state::State,
};
use application::notifications::{NotificationCursor, NotificationView};
use axum::{
    Json,
    extract::{Path, Query, State as Extract},
    http::{HeaderMap, StatusCode},
};
use domain::notifications::InvitationOutcome;
use domain::{NotificationAudience, NotificationFilter, NotificationPayload, NotificationState};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum NotificationAudienceResponse {
    Organization,
    Mailbox,
    User,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum NotificationStateResponse {
    Unread,
    Read,
    Dismissed,
}

impl From<NotificationState> for NotificationStateResponse {
    fn from(state: NotificationState) -> Self {
        match state {
            NotificationState::Unread => Self::Unread,
            NotificationState::Read => Self::Read,
            NotificationState::Dismissed => Self::Dismissed,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum InvitationOutcomeResponse {
    Accepted,
    Declined,
}

#[derive(Serialize, ToSchema)]
#[serde(untagged)]
pub enum NotificationPayloadResponse {
    ProjectCreated {
        project_name: String,
    },
    InvitationReceived {
        inviter_name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        outcome: Option<InvitationOutcomeResponse>,
    },
    InvitationAccepted {
        invitee_email: String,
        is_admin: bool,
    },
}

impl From<NotificationPayload> for NotificationPayloadResponse {
    fn from(payload: NotificationPayload) -> Self {
        match payload {
            NotificationPayload::ProjectCreated { project_name } => {
                Self::ProjectCreated { project_name }
            }
            NotificationPayload::InvitationReceived {
                inviter_name,
                outcome,
            } => Self::InvitationReceived {
                inviter_name,
                outcome: outcome.map(|outcome| match outcome {
                    InvitationOutcome::Accepted => InvitationOutcomeResponse::Accepted,
                    InvitationOutcome::Declined => InvitationOutcomeResponse::Declined,
                }),
            },
            NotificationPayload::InvitationAccepted {
                invitee_email,
                is_admin,
            } => Self::InvitationAccepted {
                invitee_email,
                is_admin,
            },
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct NotificationResponse {
    id: Uuid,
    organization_id: Uuid,
    organization_name: Option<String>,
    kind: String,
    audience: NotificationAudienceResponse,
    recipient_user_id: Option<Uuid>,
    actor_id: Uuid,
    subject_id: Uuid,
    payload: NotificationPayloadResponse,
    state: NotificationStateResponse,
    occurred_at: Timestamp,
}

impl From<NotificationView> for NotificationResponse {
    fn from(view: NotificationView) -> Self {
        let notification = view.notification;
        let (audience, recipient_user_id) = match notification.audience {
            NotificationAudience::Organization => {
                (NotificationAudienceResponse::Organization, None)
            }
            NotificationAudience::Mailbox => (NotificationAudienceResponse::Mailbox, None),
            NotificationAudience::User(user_id) => (
                NotificationAudienceResponse::User,
                Some(user_id.into_uuid()),
            ),
        };
        Self {
            id: notification.id.into_uuid(),
            organization_id: notification.organization_id.into_uuid(),
            organization_name: view.organization_name,
            kind: notification.payload.kind().to_owned(),
            audience,
            recipient_user_id,
            actor_id: notification.actor_id.into_uuid(),
            subject_id: notification.subject_id,
            payload: notification.payload.into(),
            state: view.state.into(),
            occurred_at: notification.occurred_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ActiveCountResponse {
    count: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum NotificationFilterQuery {
    Active,
    Dismissed,
    All,
}

impl From<NotificationFilterQuery> for NotificationFilter {
    fn from(filter: NotificationFilterQuery) -> Self {
        match filter {
            NotificationFilterQuery::Active => Self::Active,
            NotificationFilterQuery::Dismissed => Self::Dismissed,
            NotificationFilterQuery::All => Self::All,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NotificationPage {
    after: Option<String>,
    filter: Option<NotificationFilterQuery>,
}

fn notification_cursor(value: &str) -> Result<NotificationCursor, domain::Error> {
    let (time, id) = value.rsplit_once(',').ok_or(domain::Error::Invalid)?;
    Ok(NotificationCursor {
        occurred_at: time.parse().map_err(|_| domain::Error::Invalid)?,
        id: Uuid::parse_str(id)
            .map_err(|_| domain::Error::Invalid)?
            .into(),
    })
}

#[utoipa::path(
    get,
    path="/v1/me/notifications",
    params(
        ("after"=Option<String>,Query,description="Exclusive cursor: the last row's exact RFC 3339 occurred_at string, a comma, and its UUID id, URL-encoded as one value. Returns up to 50 older rows ordered by occurred_at DESC, id DESC; the boundary row need not still be visible."),
        ("filter"=Option<String>,Query,description="Notification visibility: active (default), dismissed, or all."),
    ),
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication and availability failures",body=ErrorBody),
        (status=200,description="Page of account-wide notifications",body=Vec<NotificationResponse>),
    )
)]
pub(crate) async fn list_notifications(
    Extract(state): Extract<State>,
    Query(page): Query<NotificationPage>,
    headers: HeaderMap,
) -> Result<Json<Vec<NotificationResponse>>, ApiError> {
    let actor = actor(&state, &headers).await?;
    let filter = page.filter.map_or(NotificationFilter::Active, Into::into);
    let after = page.after.as_deref().map(notification_cursor).transpose()?;
    Ok(Json(
        state
            .notifications
            .list(&actor, after, filter)
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

#[utoipa::path(
    get,
    path="/v1/me/notifications/active-count",
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication and availability failures",body=ErrorBody),
        (status=200,description="Number of non-dismissed notifications across the current account",body=ActiveCountResponse),
    )
)]
pub(crate) async fn active_notifications(
    Extract(state): Extract<State>,
    headers: HeaderMap,
) -> Result<Json<ActiveCountResponse>, ApiError> {
    let actor = actor(&state, &headers).await?;
    let count = state.notifications.active_count(&actor).await?;
    Ok(Json(ActiveCountResponse { count }))
}

#[utoipa::path(
    post,
    path="/v1/me/notifications/{notification}/read",
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
        ("notification"=Uuid,Path),
    ),
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication and availability failures",body=ErrorBody),
        (status=204,description="Notification marked as read"),
        (status=409,description="Dismissed notifications cannot be marked as read",body=ErrorBody),
    )
)]
pub(crate) async fn read_notification(
    Extract(state): Extract<State>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let actor = actor(&state, &headers).await?;
    state.notifications.mark_read(&actor, id.into()).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path="/v1/me/notifications/{notification}/dismiss",
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
        ("notification"=Uuid,Path),
    ),
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication and availability failures",body=ErrorBody),
        (status=204,description="Notification dismissed"),
    )
)]
pub(crate) async fn dismiss_notification(
    Extract(state): Extract<State>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let actor = actor(&state, &headers).await?;
    state.notifications.dismiss(&actor, id.into()).await?;
    Ok(StatusCode::NO_CONTENT)
}
