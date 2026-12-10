use super::{Database, transaction::set_notification_scope};
use application::notifications::{
    NotificationCursor, NotificationTransaction, NotificationUnitOfWork, NotificationView,
};
use domain::{
    Error, InvitationId, InvitationOutcome, Notification, NotificationAudience, NotificationFilter,
    NotificationId, NotificationPayload, NotificationState, UserId,
};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

fn storage(error: sqlx::Error) -> Error {
    super::errors::unavailable(error, "notifications")
}

/// Account-scoped notification transaction bound to the validated caller.
struct NotificationWork {
    tx: Transaction<'static, Postgres>,
    actor: application::Actor,
}

#[derive(sqlx::FromRow)]
struct NotificationRow {
    id: Uuid,
    organization_id: Uuid,
    organization_name: Option<String>,
    kind: String,
    audience: String,
    recipient_user_id: Option<Uuid>,
    actor_id: Uuid,
    subject_id: Uuid,
    payload: serde_json::Value,
    occurred_at: jiff_sqlx::Timestamp,
    read_at: Option<jiff_sqlx::Timestamp>,
    dismissed_at: Option<jiff_sqlx::Timestamp>,
}

impl TryFrom<NotificationRow> for NotificationView {
    type Error = Error;

    fn try_from(row: NotificationRow) -> Result<Self, Self::Error> {
        let state = NotificationState::resolve(row.read_at.is_some(), row.dismissed_at.is_some());
        Ok(Self {
            notification: Notification::new(
                row.id.into(),
                row.organization_id.into(),
                NotificationAudience::resolve(
                    &row.audience,
                    row.recipient_user_id.map(Into::into),
                )?,
                row.actor_id.into(),
                row.subject_id,
                NotificationPayload::from_snapshot(&row.kind, row.payload)?,
                row.occurred_at.to_jiff(),
            ),
            organization_name: row.organization_name,
            state,
        })
    }
}

/// Claim and dismiss an invitation's mailbox-addressed notification for the
/// responding user inside the invitation transition transaction.
pub(super) async fn claim_invitation_notice(
    tx: &mut Transaction<'_, Postgres>,
    invitation_id: InvitationId,
    organization: Uuid,
    user_id: UserId,
    outcome: InvitationOutcome,
) -> Result<(), Error> {
    let claimed = sqlx::query(
        "WITH claimed AS (
             UPDATE notifications n SET audience='user', recipient_user_id=$3,
                 payload=n.payload || jsonb_build_object('organization_name',o.name,'outcome',$4::text)
             FROM organizations o WHERE o.id=$2 AND n.organization_id=o.id
                 AND n.id=$1 AND n.audience='mailbox'
             RETURNING n.id
         ) INSERT INTO notification_user_states(notification_id,user_id,dismissed_at)
           SELECT id,$3,clock_timestamp() FROM claimed
           ON CONFLICT(notification_id,user_id) DO UPDATE SET
               dismissed_at=coalesce(notification_user_states.dismissed_at,clock_timestamp())",
    )
    .bind(invitation_id.into_uuid())
    .bind(organization)
    .bind(user_id.into_uuid())
    .bind(outcome.as_str())
    .execute(&mut **tx)
    .await
    .map_err(storage)?;
    if claimed.rows_affected() != 1 {
        return Err(Error::NotFound);
    }
    Ok(())
}

#[async_trait::async_trait]
impl NotificationUnitOfWork for Database {
    async fn begin_notifications(
        &self,
        actor: &application::Actor,
    ) -> Result<Box<dyn NotificationTransaction>, Error> {
        let mut tx = self.begin("notifications").await?;
        super::authority::lock_actor(&mut tx, actor).await?;
        let email = super::authority::live_email(&mut tx, actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        set_notification_scope(&mut tx, actor.user_id.into_uuid(), &email)
            .await
            .map_err(storage)?;
        Ok(Box::new(NotificationWork {
            tx,
            actor: actor.clone(),
        }))
    }
}

#[async_trait::async_trait]
impl NotificationTransaction for NotificationWork {
    async fn list_notifications(
        &mut self,
        after: Option<NotificationCursor>,
        filter: NotificationFilter,
    ) -> Result<Vec<NotificationView>, Error> {
        let rows = sqlx::query_as::<_, NotificationRow>(
            r"
            SELECT n.id,n.organization_id,
                   CASE WHEN n.kind='invitation.received' AND n.audience='user'
                        THEN n.payload->>'organization_name' ELSE n.organization_name END AS organization_name,
                   n.kind,n.audience,n.recipient_user_id,n.actor_id,n.subject_id,
                   CASE WHEN n.kind='invitation.received' AND n.audience='user'
                        THEN n.payload - 'organization_name' ELSE n.payload END AS payload,n.occurred_at,
                   s.read_at,s.dismissed_at
            FROM account_notifications n
            LEFT JOIN notification_user_states s
              ON s.notification_id=n.id AND s.user_id=$1
            WHERE (
                  $3='all'
                  OR ($3='active' AND s.dismissed_at IS NULL)
                  OR ($3='dismissed' AND s.dismissed_at IS NOT NULL)
              )
              AND ($2::uuid IS NULL OR (n.occurred_at,n.id) < ($4::timestamptz,$2))
            ORDER BY n.occurred_at DESC,n.id DESC LIMIT 50
            ",
        )
        .bind(self.actor.user_id.into_uuid())
        .bind(after.map(|cursor| cursor.id.into_uuid()))
        .bind(filter.as_str())
        .bind(after.map(|cursor| jiff_sqlx::Timestamp::from(cursor.occurred_at)))
        .fetch_all(&mut *self.tx)
        .await
        .map_err(storage)?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    async fn active_notification_count(&mut self) -> Result<u64, Error> {
        let count: i64 = sqlx::query_scalar(
            r"
            SELECT count(*) FROM account_notifications n
            LEFT JOIN notification_user_states s
              ON s.notification_id=n.id AND s.user_id=$1
            WHERE s.dismissed_at IS NULL
            ",
        )
        .bind(self.actor.user_id.into_uuid())
        .fetch_one(&mut *self.tx)
        .await
        .map_err(storage)?;
        u64::try_from(count).map_err(|_| Error::Unavailable)
    }

    async fn notification_state(&mut self, id: NotificationId) -> Result<NotificationState, Error> {
        let state: Option<(Option<jiff_sqlx::Timestamp>, Option<jiff_sqlx::Timestamp>)> =
            sqlx::query_as(
                r"
                SELECT s.read_at,s.dismissed_at
                FROM account_notifications n
                LEFT JOIN notification_user_states s
                  ON s.notification_id=n.id AND s.user_id=$1
                WHERE n.id=$2
                ",
            )
            .bind(self.actor.user_id.into_uuid())
            .bind(id.into_uuid())
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(storage)?;
        state
            .map(|(read, dismissed)| {
                NotificationState::resolve(read.is_some(), dismissed.is_some())
            })
            .ok_or(Error::NotFound)
    }

    async fn mark_notification_read(&mut self, id: NotificationId) -> Result<(), Error> {
        let changed = sqlx::query(
            r"
            INSERT INTO notification_user_states(notification_id,user_id,read_at)
            VALUES($1,$2,clock_timestamp())
            ON CONFLICT(notification_id,user_id) DO UPDATE
            SET read_at=coalesce(notification_user_states.read_at,clock_timestamp())
            WHERE notification_user_states.dismissed_at IS NULL
            ",
        )
        .bind(id.into_uuid())
        .bind(self.actor.user_id.into_uuid())
        .execute(&mut *self.tx)
        .await
        .map_err(storage)?
        .rows_affected();
        if changed == 1 {
            Ok(())
        } else {
            Err(Error::Conflict)
        }
    }

    async fn dismiss_notification(&mut self, id: NotificationId) -> Result<(), Error> {
        sqlx::query(
            r"
            INSERT INTO notification_user_states(notification_id,user_id,dismissed_at)
            VALUES($1,$2,clock_timestamp())
            ON CONFLICT(notification_id,user_id) DO UPDATE
            SET dismissed_at=coalesce(notification_user_states.dismissed_at,clock_timestamp())
            ",
        )
        .bind(id.into_uuid())
        .bind(self.actor.user_id.into_uuid())
        .execute(&mut *self.tx)
        .await
        .map_err(storage)?;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), Error> {
        self.tx.commit().await.map_err(storage)
    }

    async fn commit_change(mut self: Box<Self>) -> Result<(), Error> {
        super::authority::live_email(&mut self.tx, &self.actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        self.tx.commit().await.map_err(storage)
    }
}
