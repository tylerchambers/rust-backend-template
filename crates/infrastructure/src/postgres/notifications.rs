use super::{Database, transaction::AuthorizedDiscoveryWork};
use application::notifications::{
    NotificationTransaction, NotificationUnitOfWork, NotificationView,
};
use domain::{
    Error, Notification, NotificationAudience, NotificationFilter, NotificationId,
    NotificationPayload, NotificationState, UserId,
};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

fn storage(error: sqlx::Error) -> Error {
    super::errors::unavailable(error, "notifications")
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

async fn visible_notification_state(
    tx: &mut Transaction<'_, Postgres>,
    user: UserId,
    id: NotificationId,
) -> Result<NotificationState, Error> {
    let state: Option<(Option<jiff_sqlx::Timestamp>, Option<jiff_sqlx::Timestamp>)> =
        sqlx::query_as(
            r"
            SELECT s.read_at,s.dismissed_at
            FROM notifications n
            LEFT JOIN notification_user_states s
              ON s.notification_id=n.id AND s.user_id=$1
            WHERE n.id=$2
              AND (n.recipient_user_id=$1 OR EXISTS (
                  SELECT 1 FROM memberships m
                  WHERE m.organization_id=n.organization_id AND m.user_id=$1
              ))
            ",
        )
        .bind(user.into_uuid())
        .bind(id.into_uuid())
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?;
    state
        .map(|(read, dismissed)| NotificationState::resolve(read.is_some(), dismissed.is_some()))
        .ok_or(Error::NotFound)
}

#[async_trait::async_trait]
impl NotificationUnitOfWork for Database {
    async fn begin_notifications(
        &self,
        actor: &application::Actor,
    ) -> Result<Box<dyn NotificationTransaction>, Error> {
        let mut tx = self.pool.begin().await.map_err(storage)?;
        super::authority::lock_actor(&mut tx, actor).await?;
        super::authority::live_email(&mut tx, actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        sqlx::query(
            "SELECT set_config('app.notification_user_id',$1,true),\
                    set_config('app.discovery_user_id',$1,true)",
        )
        .bind(actor.user_id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        Ok(Box::new(AuthorizedDiscoveryWork {
            tx,
            user_id: actor.user_id,
        }))
    }
}

#[async_trait::async_trait]
impl NotificationTransaction for AuthorizedDiscoveryWork {
    async fn list_notifications(
        &mut self,
        user: UserId,
        after: Option<NotificationId>,
        filter: NotificationFilter,
    ) -> Result<Vec<NotificationView>, Error> {
        let rows = sqlx::query_as::<_, NotificationRow>(
            r"
            SELECT n.id,n.organization_id,o.name AS organization_name,n.kind,n.audience,
                   n.recipient_user_id,n.actor_id,n.subject_id,n.payload,n.occurred_at,
                   s.read_at,s.dismissed_at
            FROM notifications n
            LEFT JOIN organizations o ON o.id=n.organization_id
            LEFT JOIN notification_user_states s
              ON s.notification_id=n.id AND s.user_id=$1
            WHERE (n.recipient_user_id=$1 OR EXISTS (
                  SELECT 1 FROM memberships m
                  WHERE m.organization_id=n.organization_id AND m.user_id=$1
              ))
              AND (
                  $3='all'
                  OR ($3='active' AND s.dismissed_at IS NULL)
                  OR ($3='dismissed' AND s.dismissed_at IS NOT NULL)
              )
              AND (
                  $2::uuid IS NULL OR (n.occurred_at,n.id) < (
                      SELECT cursor.occurred_at,cursor.id
                      FROM notifications cursor WHERE cursor.id=$2
                  )
              )
            ORDER BY n.occurred_at DESC,n.id DESC LIMIT 50
            ",
        )
        .bind(user.into_uuid())
        .bind(after.map(NotificationId::into_uuid))
        .bind(filter.as_str())
        .fetch_all(&mut *self.tx)
        .await
        .map_err(storage)?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    async fn active_notification_count(&mut self, user: UserId) -> Result<u64, Error> {
        let count: i64 = sqlx::query_scalar(
            r"
            SELECT count(*) FROM notifications n
            LEFT JOIN notification_user_states s
              ON s.notification_id=n.id AND s.user_id=$1
            WHERE (n.recipient_user_id=$1 OR EXISTS (
                  SELECT 1 FROM memberships m
                  WHERE m.organization_id=n.organization_id AND m.user_id=$1
              ))
              AND s.dismissed_at IS NULL
            ",
        )
        .bind(user.into_uuid())
        .fetch_one(&mut *self.tx)
        .await
        .map_err(storage)?;
        u64::try_from(count).map_err(|_| Error::Unavailable)
    }

    async fn notification_state(
        &mut self,
        user: UserId,
        id: NotificationId,
    ) -> Result<NotificationState, Error> {
        visible_notification_state(&mut self.tx, user, id).await
    }

    async fn mark_notification_read(
        &mut self,
        user: UserId,
        id: NotificationId,
    ) -> Result<(), Error> {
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
        .bind(user.into_uuid())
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

    async fn dismiss_notification(
        &mut self,
        user: UserId,
        id: NotificationId,
    ) -> Result<(), Error> {
        sqlx::query(
            r"
            INSERT INTO notification_user_states(notification_id,user_id,dismissed_at)
            VALUES($1,$2,clock_timestamp())
            ON CONFLICT(notification_id,user_id) DO UPDATE
            SET dismissed_at=coalesce(notification_user_states.dismissed_at,clock_timestamp())
            ",
        )
        .bind(id.into_uuid())
        .bind(user.into_uuid())
        .execute(&mut *self.tx)
        .await
        .map_err(storage)?;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), Error> {
        self.tx.commit().await.map_err(storage)
    }

    async fn commit_change(mut self: Box<Self>, actor: &application::Actor) -> Result<(), Error> {
        super::authority::live_email(&mut self.tx, actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        self.tx.commit().await.map_err(storage)
    }
}
