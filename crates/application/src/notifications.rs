use crate::Actor;
use async_trait::async_trait;
use domain::{Error, Notification, NotificationFilter, NotificationId, NotificationState, UserId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationView {
    pub notification: Notification,
    pub organization_name: Option<String>,
    pub state: NotificationState,
}

#[derive(Debug, Clone, Copy)]
pub struct NotificationCursor {
    pub occurred_at: jiff::Timestamp,
    pub id: NotificationId,
}

#[async_trait]
pub trait NotificationTransaction: Send {
    async fn list_notifications(
        &mut self,
        user: UserId,
        after: Option<NotificationCursor>,
        filter: NotificationFilter,
    ) -> Result<Vec<NotificationView>, Error>;
    async fn active_notification_count(&mut self, user: UserId) -> Result<u64, Error>;
    async fn notification_state(
        &mut self,
        user: UserId,
        id: NotificationId,
    ) -> Result<NotificationState, Error>;
    async fn mark_notification_read(
        &mut self,
        user: UserId,
        id: NotificationId,
    ) -> Result<(), Error>;
    async fn dismiss_notification(&mut self, user: UserId, id: NotificationId)
    -> Result<(), Error>;
    async fn commit(self: Box<Self>) -> Result<(), Error>;
    /// Revalidate the actor immediately before committing a state transition.
    async fn commit_change(self: Box<Self>, actor: &Actor) -> Result<(), Error>;
}

#[async_trait]
pub trait NotificationUnitOfWork: Send + Sync {
    /// Begin an account-scoped transaction and validate the live actor before
    /// enabling notification visibility across the actor's organizations.
    async fn begin_notifications(
        &self,
        actor: &Actor,
    ) -> Result<Box<dyn NotificationTransaction>, Error>;
}

pub struct Notifications {
    uow: std::sync::Arc<dyn NotificationUnitOfWork>,
}

impl Notifications {
    #[must_use]
    pub fn new(uow: std::sync::Arc<dyn NotificationUnitOfWork>) -> Self {
        Self { uow }
    }

    /// List up to 50 matching notifications in descending issue-time order.
    ///
    /// # Errors
    /// Rejects stale sessions and propagates storage failures.
    pub async fn list(
        &self,
        actor: &Actor,
        after: Option<NotificationCursor>,
        filter: NotificationFilter,
    ) -> Result<Vec<NotificationView>, Error> {
        let mut tx = self.uow.begin_notifications(actor).await?;
        let notifications = tx.list_notifications(actor.user_id, after, filter).await?;
        tx.commit().await?;
        Ok(notifications)
    }

    /// Count all non-dismissed notifications, independently of list pagination.
    ///
    /// # Errors
    /// Rejects stale sessions and propagates storage failures.
    pub async fn active_count(&self, actor: &Actor) -> Result<u64, Error> {
        let mut tx = self.uow.begin_notifications(actor).await?;
        let count = tx.active_notification_count(actor.user_id).await?;
        tx.commit().await?;
        Ok(count)
    }

    /// Mark a visible notification read. Reading is idempotent; dismissed is terminal.
    ///
    /// # Errors
    /// Returns `Conflict` for a dismissed notification and `NotFound` for an
    /// unknown notification or one not addressed to the actor.
    pub async fn mark_read(&self, actor: &Actor, id: NotificationId) -> Result<(), Error> {
        let mut tx = self.uow.begin_notifications(actor).await?;
        if tx.notification_state(actor.user_id, id).await? == NotificationState::Dismissed {
            return Err(Error::Conflict);
        }
        tx.mark_notification_read(actor.user_id, id).await?;
        tx.commit_change(actor).await
    }

    /// Dismiss a notification for this user only. Dismissal is idempotent and terminal.
    ///
    /// # Errors
    /// Returns `NotFound` for an unknown or unauthorized notification and
    /// propagates session and storage failures.
    pub async fn dismiss(&self, actor: &Actor, id: NotificationId) -> Result<(), Error> {
        let mut tx = self.uow.begin_notifications(actor).await?;
        let state = tx.notification_state(actor.user_id, id).await?;
        if state != NotificationState::Dismissed {
            tx.dismiss_notification(actor.user_id, id).await?;
        }
        tx.commit_change(actor).await
    }
}
