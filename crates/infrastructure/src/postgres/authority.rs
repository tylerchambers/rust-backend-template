//! Explicit identity -> session ordering shared by tenant authority readers.
use super::sessions::live_session_predicate;
use application::Actor;
use domain::Error;
use sqlx::{Postgres, Transaction};

fn storage(error: sqlx::Error) -> Error {
    super::errors::unavailable(error, "identity")
}

pub(crate) async fn lock_actor(
    tx: &mut Transaction<'_, Postgres>,
    actor: &Actor,
) -> Result<(), Error> {
    sqlx::query("SELECT id FROM users WHERE id=$1 FOR SHARE")
        .bind(actor.user_id.into_uuid())
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?;
    sqlx::query("SELECT id FROM sessions WHERE id=$1 AND user_id=$2 FOR SHARE")
        .bind(actor.session_id.into_uuid())
        .bind(actor.user_id.into_uuid())
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?;
    Ok(())
}

/// Recheck time-sensitive authority in a fresh statement after all lock waits.
/// Caller must already hold the identity and session locks until publication.
pub(crate) async fn live_email(
    tx: &mut Transaction<'_, Postgres>,
    actor: &Actor,
) -> Result<Option<String>, Error> {
    sqlx::query_scalar(concat!(
        r"
        SELECT u.email
        FROM users u JOIN sessions s ON s.user_id=u.id
        WHERE u.id=$1 AND s.id=$2
        AND ",
        live_session_predicate!("s.", "u."),
        r"
        ",
    ))
    .bind(actor.user_id.into_uuid())
    .bind(actor.session_id.into_uuid())
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)
}

/// The caller has already established session liveness. Scope is persisted on
/// the session (and survives token rotation), never taken from the browser.
pub(super) async fn require_account_scope(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    session: Uuid,
) -> Result<(), Error> {
    let unrestricted: bool = sqlx::query_scalar(
        "SELECT work_organization_id IS NULL FROM sessions WHERE id=$1 AND user_id=$2",
    )
    .bind(session)
    .bind(user)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?
    .ok_or(Error::Unauthenticated)?;
    if unrestricted {
        Ok(())
    } else {
        Err(Error::Forbidden)
    }
}

use super::transaction::{TenantWork, set_notification_user};
use application::authority::{
    OrganizationLockedAuthority, PrecheckedAuthority, TenantAuthority, UsersLockedAdminAuthority,
};
use application::invitations::AuthorizedInvitationTransaction;
use application::memberships::{
    AuthorizedMembershipTransaction, MembershipTransaction, OwnMembership,
};
use async_trait::async_trait;
use domain::{OrganizationId, UserId};
use std::marker::PhantomData;
use uuid::Uuid;

pub(crate) struct Prechecked;
pub(crate) struct OrgLocked;
pub(crate) struct UsersLocked;

/// Zero-cost typestate wrapper enforcing `precheck -> lock_organization ->
/// lock_users -> post-wait authorization` across PostgreSQL transactions.
pub(crate) struct StagedTenantWork<S> {
    pub(crate) work: TenantWork,
    _state: PhantomData<fn() -> S>,
}

impl TenantWork {
    pub(crate) fn into_stage<S>(self) -> StagedTenantWork<S> {
        StagedTenantWork {
            work: self,
            _state: PhantomData,
        }
    }

    /// Caller already holds organization, identity and session locks. Keep the
    /// approved deadline through publication, including intentional self-leave.
    pub(super) async fn require_work_access(&mut self, actor: &Actor) -> Result<(), Error> {
        self.authority_until = sqlx::query_scalar("SELECT deadline FROM public.work_access_until($1,$2,$3) AS deadline WHERE deadline>clock_timestamp()")
            .bind(actor.user_id.into_uuid()).bind(actor.session_id.into_uuid()).bind(self.organization)
            .fetch_optional(&mut *self.tx).await.map_err(storage)?;
        self.authority_until.ok_or(Error::Forbidden)?;
        Ok(())
    }

    pub(crate) async fn precheck_admin_row(
        &mut self,
        actor: &Actor,
        organization: OrganizationId,
    ) -> Result<(), Error> {
        self.precheck_membership(actor, organization, true).await
    }

    async fn precheck_membership(
        &mut self,
        actor: &Actor,
        organization: OrganizationId,
        require_admin: bool,
    ) -> Result<(), Error> {
        // Non-locking MVCC check: reject unauthorized callers before acquiring
        // organization or identity row locks.
        let allowed: bool = sqlx::query_scalar(concat!(
            r"
            SELECT EXISTS(
                SELECT 1
                FROM memberships m
                JOIN users u ON u.id = m.user_id
                JOIN sessions s ON s.user_id = u.id
                WHERE m.organization_id = $1
                  AND m.user_id = $2
                  AND (NOT $4 OR m.is_admin)
                  AND s.id = $3 AND public.work_access_until($2,$3,$1)>clock_timestamp()
                  AND ",
            live_session_predicate!("s.", "u."),
            r"
            )
            ",
        ))
        .bind(organization.into_uuid())
        .bind(actor.user_id.into_uuid())
        .bind(actor.session_id.into_uuid())
        .bind(require_admin)
        .fetch_one(&mut *self.tx)
        .await
        .map_err(storage)?;
        if allowed {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }

    pub(super) async fn lock_organization_row(&mut self) -> Result<(), Error> {
        // Serialize administration decisions without blocking foreign key checks.
        // Return Forbidden (not NotFound) so missing and foreign tenants stay indistinguishable.
        sqlx::query("SELECT id FROM organizations WHERE id=$1 AND NOT archived FOR NO KEY UPDATE")
            .bind(self.organization)
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(storage)?
            .ok_or(Error::Forbidden)?;
        Ok(())
    }

    pub(super) async fn lock_user_rows(&mut self, users: &[UserId]) -> Result<(), Error> {
        let ids: Vec<Uuid> = users.iter().map(|user| user.into_uuid()).collect();
        // One row per identity, UUID order, final strength: no later lock upgrades.
        sqlx::query("SELECT id FROM users WHERE id=ANY($1) ORDER BY id FOR UPDATE")
            .bind(ids)
            .fetch_all(&mut *self.tx)
            .await
            .map_err(storage)?;
        Ok(())
    }
}

pub(crate) trait IntoLocked<Locked: ?Sized> {
    fn into_locked(self) -> Box<Locked>;
}

impl IntoLocked<dyn UsersLockedAdminAuthority<dyn AuthorizedMembershipTransaction>>
    for StagedTenantWork<UsersLocked>
{
    fn into_locked(
        self,
    ) -> Box<dyn UsersLockedAdminAuthority<dyn AuthorizedMembershipTransaction>> {
        Box::new(self)
    }
}

impl IntoLocked<dyn UsersLockedAdminAuthority<dyn AuthorizedInvitationTransaction>>
    for StagedTenantWork<UsersLocked>
{
    fn into_locked(
        self,
    ) -> Box<dyn UsersLockedAdminAuthority<dyn AuthorizedInvitationTransaction>> {
        Box::new(self)
    }
}

pub(crate) trait IntoAuthorized<M: ?Sized> {
    fn into_authorized(self) -> Box<M>;
}

impl IntoAuthorized<dyn AuthorizedMembershipTransaction> for TenantWork {
    fn into_authorized(self) -> Box<dyn AuthorizedMembershipTransaction> {
        Box::new(self)
    }
}

impl IntoAuthorized<dyn AuthorizedInvitationTransaction> for TenantWork {
    fn into_authorized(self) -> Box<dyn AuthorizedInvitationTransaction> {
        Box::new(self)
    }
}

#[async_trait]
impl TenantAuthority for TenantWork {
    async fn admin_status(
        &mut self,
        actor: &Actor,
        organization: OrganizationId,
    ) -> Result<bool, Error> {
        // A concurrent archive must finish (or wait for this transaction)
        // before we lock an identity, membership or project. KEY SHARE
        // remains compatible with ordinary NO KEY UPDATE administration.
        sqlx::query("SELECT id FROM organizations WHERE id=$1 AND NOT archived FOR KEY SHARE")
            .bind(organization.into_uuid())
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(storage)?
            .ok_or(Error::Forbidden)?;
        self.locked_org_is_admin(actor, organization).await
    }
}

impl TenantWork {
    pub(super) async fn locked_org_is_admin(
        &mut self,
        actor: &Actor,
        organization: OrganizationId,
    ) -> Result<bool, Error> {
        super::authority::lock_actor(&mut self.tx, actor).await?;
        let is_admin: Option<bool> = sqlx::query_scalar(
            r"
            SELECT is_admin FROM memberships
            WHERE organization_id=$1 AND user_id=$2
            FOR SHARE
            ",
        )
        .bind(organization.into_uuid())
        .bind(actor.user_id.into_uuid())
        .fetch_optional(&mut *self.tx)
        .await
        .map_err(storage)?;
        super::authority::live_email(&mut self.tx, actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        let is_admin = is_admin.ok_or(Error::Forbidden)?;
        self.require_work_access(actor).await?;
        set_notification_user(&mut self.tx, actor.user_id.into_uuid())
            .await
            .map_err(storage)?;
        Ok(is_admin)
    }
}

#[async_trait]
impl MembershipTransaction for TenantWork {
    async fn authorize_leave(mut self: Box<Self>, actor: &Actor) -> Result<OwnMembership, Error> {
        let organization = self.organization.into();
        self.precheck_membership(actor, organization, false).await?;
        self.lock_organization_row().await?;
        self.lock_user_rows(&[actor.user_id]).await?;
        self.locked_org_is_admin(actor, organization).await?;
        Ok(OwnMembership::new(self, actor))
    }

    async fn precheck_admin(
        mut self: Box<Self>,
        actor: &Actor,
        organization: OrganizationId,
    ) -> Result<
        Box<
            dyn PrecheckedAuthority<
                dyn UsersLockedAdminAuthority<dyn AuthorizedMembershipTransaction>,
            >,
        >,
        Error,
    > {
        self.precheck_admin_row(actor, organization).await?;
        Ok(Box::new((*self).into_stage::<Prechecked>()))
    }
}

#[async_trait]
impl<Locked> PrecheckedAuthority<Locked> for StagedTenantWork<Prechecked>
where
    Locked: ?Sized + 'static,
    StagedTenantWork<UsersLocked>: IntoLocked<Locked>,
{
    async fn lock_organization(
        mut self: Box<Self>,
    ) -> Result<Box<dyn OrganizationLockedAuthority<Locked>>, Error> {
        self.work.lock_organization_row().await?;
        Ok(Box::new(self.work.into_stage::<OrgLocked>()))
    }
}

#[async_trait]
impl<Locked> OrganizationLockedAuthority<Locked> for StagedTenantWork<OrgLocked>
where
    Locked: ?Sized + 'static,
    StagedTenantWork<UsersLocked>: IntoLocked<Locked>,
{
    async fn lock_users(mut self: Box<Self>, users: &[UserId]) -> Result<Box<Locked>, Error> {
        self.work.lock_user_rows(users).await?;
        Ok(self.work.into_stage::<UsersLocked>().into_locked())
    }
}

#[async_trait]
impl<M> UsersLockedAdminAuthority<M> for StagedTenantWork<UsersLocked>
where
    M: ?Sized + 'static,
    TenantWork: IntoAuthorized<M>,
{
    async fn authorize_admin(
        mut self: Box<Self>,
        actor: &Actor,
        organization: OrganizationId,
    ) -> Result<Box<M>, Error> {
        if !self.work.locked_org_is_admin(actor, organization).await? {
            return Err(Error::Forbidden);
        }
        Ok(self.work.into_authorized())
    }
}
