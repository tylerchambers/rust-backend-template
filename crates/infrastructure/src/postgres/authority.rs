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
/// An email change invalidates the old invocation, not the browser's session.
/// In particular, a waiting self-invitation must not go to a released mailbox.
pub(crate) async fn live_email(
    tx: &mut Transaction<'_, Postgres>,
    actor: &Actor,
) -> Result<Option<String>, Error> {
    sqlx::query_scalar(concat!(
        r"
        SELECT u.email
        FROM users u JOIN sessions s ON s.user_id=u.id
        WHERE u.id=$1 AND s.id=$2 AND u.verified_at=$3
        AND ",
        live_session_predicate!("s.", "u."),
        r"
        ",
    ))
    .bind(actor.user_id.into_uuid())
    .bind(actor.session_id.into_uuid())
    .bind(jiff_sqlx::Timestamp::from(actor.email_verified_at))
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)
}

use super::transaction::{TenantWork, set_notification_user};
use application::authority::TenantAuthority;
use application::memberships::{
    AuthorizedMembershipTransaction, MembershipTransaction, OwnMembership,
};
use async_trait::async_trait;
use domain::{OrganizationId, UserId};
use uuid::Uuid;

impl TenantWork {
    /// The one membership-authority lock sequence: a non-locking pre-check,
    /// the organization row, every involved identity (always the actor) in UUID
    /// order at final strength, then re-verification after the lock waits.
    async fn lock_membership_authority(
        &mut self,
        actor: &Actor,
        organization: OrganizationId,
        targets: &[UserId],
        require_admin: bool,
    ) -> Result<(), Error> {
        self.precheck_membership(actor, organization, require_admin)
            .await?;
        self.lock_organization_row().await?;
        let mut users = vec![actor.user_id];
        users.extend(targets.iter().filter(|&&user| user != actor.user_id));
        self.lock_user_rows(&users).await?;
        let is_admin = self.locked_org_is_admin(actor, organization).await?;
        if require_admin && !is_admin {
            return Err(Error::Forbidden);
        }
        Ok(())
    }

    pub(super) async fn authorize_admin_mutation(
        &mut self,
        actor: &Actor,
        organization: OrganizationId,
        targets: &[UserId],
    ) -> Result<(), Error> {
        self.lock_membership_authority(actor, organization, targets, true)
            .await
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
                  AND s.id = $3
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
        self.lock_membership_authority(actor, organization, &[], false)
            .await?;
        Ok(OwnMembership::new(self, actor))
    }

    async fn authorize_admin(
        mut self: Box<Self>,
        actor: &Actor,
        organization: OrganizationId,
        targets: &[UserId],
    ) -> Result<Box<dyn AuthorizedMembershipTransaction>, Error> {
        self.authorize_admin_mutation(actor, organization, targets)
            .await?;
        Ok(self)
    }
}
