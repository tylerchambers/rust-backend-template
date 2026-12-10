use super::{Database, errors};
use application::Actor;
use application::transaction::{NotificationPublisher, TenantTransaction};
use async_trait::async_trait;
use domain::Error;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;
pub(crate) struct TenantWork {
    pub(crate) tx: Transaction<'static, Postgres>,
    pub(crate) organization: Uuid,
    pub(crate) db: Database,
    pub(crate) authority_until: Option<jiff_sqlx::Timestamp>,
}

/// Account-scoped discovery transaction with no tenant selected.
pub(crate) struct DiscoveryWork {
    pub(crate) tx: Transaction<'static, Postgres>,
}

/// Account-scoped discovery transaction after locked live-session validation
/// and `app.discovery_user_id` activation.
pub(crate) struct AuthorizedDiscoveryWork {
    pub(crate) tx: Transaction<'static, Postgres>,
    pub(crate) actor: Actor,
}
fn storage(error: sqlx::Error) -> Error {
    errors::unavailable(error, "tenant")
}

pub(super) async fn select_tenant(
    tx: &mut Transaction<'_, Postgres>,
    organization: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT set_config('app.organization_id',$1::uuid::text,true)")
        .bind(organization)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn set_discovery_user(
    tx: &mut Transaction<'_, Postgres>,
    user: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT set_config('app.discovery_user_id',COALESCE($1::uuid::text,''),true)")
        .bind(user)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn set_invitation_recipient(
    tx: &mut Transaction<'_, Postgres>,
    email: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT set_config('app.invitation_recipient',COALESCE($1,''),true)")
        .bind(email)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn set_notification_user(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT set_config('app.notification_user_id',$1::uuid::text,true)")
        .bind(user)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn set_tenant_and_clear_recipient(
    tx: &mut Transaction<'_, Postgres>,
    organization: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT set_config('app.invitation_recipient','',true), \
                set_config('app.organization_id',$1::uuid::text,true)",
    )
    .bind(organization)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn set_recipient_and_notification_user(
    tx: &mut Transaction<'_, Postgres>,
    email: &str,
    user: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT set_config('app.invitation_recipient',$1,true), \
                set_config('app.notification_user_id',$2::uuid::text,true)",
    )
    .bind(email)
    .bind(user)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn set_discovery_and_recipient(
    tx: &mut Transaction<'_, Postgres>,
    user: Option<Uuid>,
    email: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT set_config('app.discovery_user_id',COALESCE($1::uuid::text,''),true), \
                set_config('app.invitation_recipient',COALESCE($2,''),true)",
    )
    .bind(user)
    .bind(email)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn set_notification_scope(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    email: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT set_config('app.notification_user_id',$1::uuid::text,true), \
                set_config('app.discovery_user_id',$1::uuid::text,true), \
                set_config('app.invitation_recipient',$2,true)",
    )
    .bind(user)
    .bind(email)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Acquire `FOR NO KEY UPDATE` on each tenant in caller-supplied deterministic order.
pub(super) async fn lock_organizations(
    tx: &mut Transaction<'_, Postgres>,
    orgs: &[Uuid],
) -> Result<(), sqlx::Error> {
    for &org in orgs {
        select_tenant(tx, org).await?;
        sqlx::query("SELECT id FROM organizations WHERE id=$1 FOR NO KEY UPDATE")
            .bind(org)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

impl Database {
    pub(super) async fn begin(
        &self,
        operation: &'static str,
    ) -> Result<Transaction<'static, Postgres>, Error> {
        riverqueue::database::begin_postgres(&self.pool)
            .await
            .map_err(|error| errors::unavailable(error, operation))
    }

    pub(super) async fn tenant_work(
        &self,
        organization: domain::OrganizationId,
    ) -> Result<TenantWork, domain::Error> {
        let tx = self
            .begin_tenant(organization.into_uuid())
            .await
            .map_err(|error| errors::unavailable(error, "tenant"))?;
        Ok(TenantWork {
            tx,
            authority_until: None,
            organization: organization.into_uuid(),
            db: self.clone(),
        })
    }

    async fn discovery_work(&self) -> Result<DiscoveryWork, Error> {
        let tx = self.begin("tenant").await?;
        Ok(DiscoveryWork { tx })
    }
    /// Begin a cancellation-safe transaction with transaction-local tenant context.
    /// The caller must validate actor authority before performing tenant work.
    ///
    /// # Errors
    /// Propagates database begin/context-setting errors.
    pub async fn begin_tenant(
        &self,
        organization: Uuid,
    ) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
        let mut tx = riverqueue::database::begin_postgres(&self.pool).await?;
        select_tenant(&mut tx, organization).await?;
        Ok(tx)
    }
}
#[async_trait]
impl application::administration::AdminReadUnitOfWork for Database {
    async fn begin_admin_read(
        &self,
        org: domain::OrganizationId,
    ) -> Result<Box<dyn application::administration::AdminReadTransaction>, Error> {
        Ok(Box::new(self.tenant_work(org).await?))
    }
}

#[async_trait::async_trait]
impl application::projects::ProjectUnitOfWork for Database {
    async fn begin_projects(
        &self,
        organization: domain::OrganizationId,
    ) -> Result<Box<dyn application::projects::ProjectTransaction>, domain::Error> {
        Ok(Box::new(self.tenant_work(organization).await?))
    }
}

#[async_trait::async_trait]
impl application::organizations::OrganizationUnitOfWork for Database {
    async fn begin_discovery(
        &self,
    ) -> Result<Box<dyn application::organizations::DiscoveryTransaction>, Error> {
        Ok(Box::new(self.discovery_work().await?))
    }

    async fn begin_organization(
        &self,
        organization: domain::OrganizationId,
    ) -> Result<Box<dyn application::organizations::OrganizationTransaction>, domain::Error> {
        Ok(Box::new(self.tenant_work(organization).await?))
    }
}

#[async_trait::async_trait]
impl application::memberships::MembershipUnitOfWork for Database {
    async fn begin_memberships(
        &self,
        organization: domain::OrganizationId,
    ) -> Result<Box<dyn application::memberships::MembershipTransaction>, domain::Error> {
        Ok(Box::new(self.tenant_work(organization).await?))
    }
}
#[async_trait]
impl NotificationPublisher for TenantWork {
    async fn notify(&mut self, notification: &domain::Notification) -> Result<(), Error> {
        sqlx::query(
            r"
            INSERT INTO notifications(
                id,organization_id,kind,audience,recipient_user_id,actor_id,
                subject_id,payload,dedupe_key,occurred_at
            ) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)
            ",
        )
        .bind(notification.id.into_uuid())
        .bind(notification.organization_id.into_uuid())
        .bind(notification.payload.kind())
        .bind(notification.audience.as_str())
        .bind(
            notification
                .audience
                .recipient_user_id()
                .map(domain::UserId::into_uuid),
        )
        .bind(notification.actor_id.into_uuid())
        .bind(notification.subject_id)
        .bind(notification.payload.snapshot())
        .bind(notification.dedupe_key())
        .bind(jiff_sqlx::Timestamp::from(notification.occurred_at))
        .execute(&mut *self.tx)
        .await
        .map_err(storage)?;
        Ok(())
    }
}

#[async_trait]
impl TenantTransaction for TenantWork {
    async fn audit(&mut self, actor: &Actor, action: &str, subject: Uuid) -> Result<(), Error> {
        sqlx::query(
            r"
            INSERT INTO audit_events(id,organization_id,actor_id,action,subject,correlation_id)
            VALUES($1,$2,$3,$4,$5,$6)
            ",
        )
        .bind(Uuid::now_v7())
        .bind(self.organization)
        .bind(actor.user_id.into_uuid())
        .bind(action)
        .bind(subject)
        .bind(actor.correlation_id)
        .execute(&mut *self.tx)
        .await
        .map_err(storage)?;
        Ok(())
    }
    async fn commit(mut self: Box<Self>) -> Result<(), Error> {
        // Membership changes may intentionally retire the caller's own proof
        // or session. Their already locked authority must still be in time,
        // including after audit, queue or cache waits.
        if let Some(until) = self.authority_until {
            let current: bool = sqlx::query_scalar("SELECT $1::timestamptz > clock_timestamp()")
                .bind(until)
                .fetch_one(&mut *self.tx)
                .await
                .map_err(storage)?;
            if !current {
                return Err(Error::Forbidden);
            }
        }
        self.tx.commit().await.map_err(storage)
    }
}
