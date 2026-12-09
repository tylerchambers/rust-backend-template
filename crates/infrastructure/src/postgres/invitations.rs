use super::{
    Database,
    authentication::{admit_budget, lock_mailboxes, token_hash},
    authority::{Prechecked, StagedTenantWork, UsersLocked, live_email, lock_actor},
    transaction::TenantWork,
};
use application::Actor;
use application::authority::{PrecheckedAuthority, UsersLockedAdminAuthority};
use application::invitations::{
    AuthorizedInvitationIssue, AuthorizedInvitationTransaction, InvitationTransaction,
    InvitationUnitOfWork, ReceivedInvitation, UsersLockedInvitationAcceptance,
};
use application::transaction::TenantTransaction;
use domain::{EmailAddress, Error, InvitationId, OrganizationId};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;
/// Single authoritative SQL predicate for a still-pending invitation.
macro_rules! pending_invitation_predicate {
    () => {
        "accepted_at IS NULL AND revoked_at IS NULL AND declined_at IS NULL AND expires_at > clock_timestamp()"
    };
}
pub(super) use pending_invitation_predicate;

fn storage(error: sqlx::Error) -> Error {
    super::errors::unavailable(error, "invitations")
}
impl Database {
    /// Replace the token hash only for a still-deliverable invitation.
    ///
    /// # Errors
    /// Returns `Unavailable` on database failure. Missing or inactive invitations return `None`.
    pub async fn prepare_invitation_delivery(
        &self,
        org: Uuid,
        id: Uuid,
        token: &str,
    ) -> Result<Option<String>, Error> {
        let mut tx = self.begin_tenant(org).await.map_err(storage)?;
        // Follow tenant writer lock order. An organization deleted while the
        // worker waited cannot deliver old jobs; independent workers can share this lock.
        let exists = sqlx::query("SELECT id FROM organizations WHERE id=$1 FOR SHARE")
            .bind(org)
            .fetch_optional(&mut *tx)
            .await
            .map_err(storage)?
            .is_some();
        if !exists {
            tx.commit().await.map_err(storage)?;
            return Ok(None);
        }
        let email = sqlx::query_scalar(concat!(
            "UPDATE invitations SET token_hash=$1 ",
            "WHERE id=$2 AND organization_id=$3 AND ",
            pending_invitation_predicate!(),
            " RETURNING email",
        ))
        .bind(token_hash(token))
        .bind(id)
        .bind(org)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(email)
    }
}

/// Activate SELECT-only mailbox visibility. Never use a client-supplied address.
async fn recipient_scope(
    tx: &mut Transaction<'_, Postgres>,
    actor: &Actor,
) -> Result<String, Error> {
    let email = live_email(tx, actor).await?.ok_or(Error::Unauthenticated)?;
    sqlx::query("SELECT set_config('app.invitation_recipient',$1,true)")
        .bind(&email)
        .execute(&mut **tx)
        .await
        .map_err(storage)?;
    Ok(email)
}

#[async_trait::async_trait]
impl InvitationUnitOfWork for Database {
    async fn begin_invitations(
        &self,
        organization: OrganizationId,
    ) -> Result<Box<dyn InvitationTransaction>, Error> {
        Ok(Box::new(self.tenant_work(organization).await?))
    }

    async fn received_invitations(
        &self,
        actor: &Actor,
        after: Option<InvitationId>,
    ) -> Result<Vec<ReceivedInvitation>, Error> {
        let mut tx = self.pool.begin().await.map_err(storage)?;
        lock_actor(&mut tx, actor).await?;
        let email = recipient_scope(&mut tx, actor).await?;
        let rows = sqlx::query_as::<_, (Uuid, Uuid, String, bool, jiff_sqlx::Timestamp)>(concat!(
            "SELECT i.id,o.id,o.name,i.is_admin,i.expires_at FROM invitations i ",
            "JOIN organizations o ON o.id=i.organization_id ",
            "WHERE i.email=$1 AND ($2::uuid IS NULL OR i.id>$2) AND ",
            pending_invitation_predicate!(),
            " ORDER BY i.id LIMIT 50"
        ))
        .bind(email)
        .bind(after.map(InvitationId::into_uuid))
        .fetch_all(&mut *tx)
        .await
        .map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(rows
            .into_iter()
            .map(
                |(id, org, organization_name, is_admin, expires_at)| ReceivedInvitation {
                    id: id.into(),
                    organization_id: org.into(),
                    organization_name,
                    is_admin,
                    expires_at: expires_at.to_jiff(),
                },
            )
            .collect())
    }

    async fn decline_invitation(
        &self,
        actor: &Actor,
        id: InvitationId,
    ) -> Result<Box<dyn TenantTransaction>, Error> {
        // An unknown or foreign offer must not acquire locks in another tenant.
        let mut tx = self.pool.begin().await.map_err(storage)?;
        let email = recipient_scope(&mut tx, actor).await?;
        let organization: Uuid = sqlx::query_scalar(concat!(
            "SELECT organization_id FROM invitations WHERE id=$1 AND email=$2 AND ",
            pending_invitation_predicate!()
        ))
        .bind(id.into_uuid())
        .bind(email)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)?;

        // Switch to exactly the discovered tenant, dropping mailbox visibility.
        sqlx::query("SELECT set_config('app.invitation_recipient','',true), set_config('app.organization_id',$1,true)")
            .bind(organization.to_string())
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        let mut work = TenantWork {
            tx,
            organization,
            db: self.clone(),
        };
        work.lock_organization_row()
            .await
            .map_err(|error| match error {
                Error::Forbidden => Error::NotFound,
                other => other,
            })?;
        lock_actor(&mut work.tx, actor).await?;
        // Recheck mailbox, session lifetime and grant expiry after the final row lock.
        sqlx::query("SELECT id FROM invitations WHERE id=$1 AND organization_id=$2 FOR UPDATE")
            .bind(id.into_uuid())
            .bind(organization)
            .fetch_optional(&mut *work.tx)
            .await
            .map_err(storage)?
            .ok_or(Error::NotFound)?;
        let email = live_email(&mut work.tx, actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        let changed = sqlx::query(concat!(
            "UPDATE invitations SET declined_at=clock_timestamp(), token_hash=NULL ",
            "WHERE id=$1 AND organization_id=$2 AND email=$3 AND ",
            pending_invitation_predicate!()
        ))
        .bind(id.into_uuid())
        .bind(organization)
        .bind(email)
        .execute(&mut *work.tx)
        .await
        .map_err(storage)?;
        if changed.rows_affected() != 1 {
            return Err(Error::NotFound);
        }
        Ok(Box::new(work))
    }
}

#[async_trait::async_trait]
impl AuthorizedInvitationTransaction for TenantWork {
    async fn revoke_invitation(&mut self, id: InvitationId) -> Result<(), Error> {
        let n = sqlx::query(concat!(
            "UPDATE invitations SET revoked_at=clock_timestamp() ",
            "WHERE id=$1 AND organization_id=$2 AND ",
            pending_invitation_predicate!(),
        ))
        .bind(id.into_uuid())
        .bind(self.organization)
        .execute(&mut *self.tx)
        .await
        .map_err(storage)?
        .rows_affected();
        if n == 1 { Ok(()) } else { Err(Error::NotFound) }
    }
}

struct LockedIssue<'a> {
    work: Box<TenantWork>,
    recipient: &'a EmailAddress,
}

#[async_trait::async_trait]
impl AuthorizedInvitationIssue for LockedIssue<'_> {
    async fn publish(
        self: Box<Self>,
        id: InvitationId,
        inviter: domain::UserId,
        is_admin: bool,
        expires_at: jiff::Timestamp,
        correlation_id: Uuid,
    ) -> Result<Box<dyn TenantTransaction>, Error> {
        let LockedIssue {
            mut work,
            recipient,
        } = *self;
        let email = recipient.as_str();
        admit_budget(&work.db.pool, &format!("invite-email:{email}"), 5).await?;
        sqlx::query(
            r"
            INSERT INTO invitations(
                id,organization_id,invited_by_user_id,email,is_admin,token_hash,expires_at
            ) VALUES($1,$2,$3,$4,$5,NULL,$6)
            ",
        )
        .bind(id.into_uuid())
        .bind(work.organization)
        .bind(inviter.into_uuid())
        .bind(email)
        .bind(is_admin)
        .bind(jiff_sqlx::Timestamp::from(expires_at))
        .execute(&mut *work.tx)
        .await
        .map_err(storage)?;
        work.db
            .jobs
            .insert(crate::river::jobs::InvitationEmail {
                correlation_id,
                organization_id: work.organization,
                invitation_id: id.into_uuid(),
            })
            .opts(riverqueue::InsertOpts::default().with_max_attempts(5))
            .tx(&mut work.tx)
            .await
            .map_err(|_| Error::Unavailable)?;
        Ok(work)
    }
}

#[async_trait::async_trait]
impl InvitationTransaction for TenantWork {
    async fn authorize_issuance<'a>(
        mut self: Box<Self>,
        actor: &Actor,
        recipient: &'a EmailAddress,
    ) -> Result<Box<dyn AuthorizedInvitationIssue + 'a>, Error> {
        let org = self.organization.into();
        self.precheck_admin_row(actor, org).await?;
        self.lock_organization_row().await?;
        lock_mailboxes(&mut self.tx, recipient.as_str(), None).await?;
        self.lock_user_rows(&[actor.user_id]).await?;
        if !self.locked_org_is_admin(actor, org).await? {
            return Err(Error::Forbidden);
        }
        // An exhausted organization must not spend another tenant's recipient
        // budget, including when the supplemental Redis limiter is configured.
        admit_budget(
            &self.db.pool,
            &format!("invite-org:{}", self.organization),
            20,
        )
        .await?;
        Ok(Box::new(LockedIssue {
            work: self,
            recipient,
        }))
    }

    async fn precheck_admin(
        mut self: Box<Self>,
        actor: &Actor,
        organization: OrganizationId,
    ) -> Result<
        Box<
            dyn PrecheckedAuthority<
                dyn UsersLockedAdminAuthority<dyn AuthorizedInvitationTransaction>,
            >,
        >,
        Error,
    > {
        self.precheck_admin_row(actor, organization).await?;
        Ok(Box::new((*self).into_stage::<Prechecked>()))
    }

    async fn precheck_invitation(
        mut self: Box<Self>,
        actor: &Actor,
        id: InvitationId,
        token: &str,
    ) -> Result<Box<dyn PrecheckedAuthority<dyn UsersLockedInvitationAcceptance>>, Error> {
        // Non-locking MVCC check: reject invalid or uninvited callers before
        // acquiring organization or identity row locks.
        let email = super::authority::live_email(&mut self.tx, actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        let pending: bool = sqlx::query_scalar(concat!(
            "SELECT EXISTS(SELECT 1 FROM invitations ",
            "WHERE id = $1 AND organization_id = $2 AND email = $3 AND token_hash = $4 AND ",
            pending_invitation_predicate!(),
            ")",
        ))
        .bind(id.into_uuid())
        .bind(self.organization)
        .bind(email)
        .bind(token_hash(token))
        .fetch_one(&mut *self.tx)
        .await
        .map_err(storage)?;
        if pending {
            Ok(Box::new((*self).into_stage::<Prechecked>()))
        } else {
            Err(Error::Forbidden)
        }
    }
}

#[async_trait::async_trait]
impl UsersLockedInvitationAcceptance for StagedTenantWork<UsersLocked> {
    async fn accept_invitation(
        mut self: Box<Self>,
        actor: &Actor,
        id: InvitationId,
        token: &str,
    ) -> Result<
        (
            Box<dyn TenantTransaction>,
            application::invitations::AcceptedInvitation,
        ),
        Error,
    > {
        super::authority::lock_actor(&mut self.work.tx, actor).await?;
        let email = super::authority::live_email(&mut self.work.tx, actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        let accepted: Option<(bool, Uuid, String)> = sqlx::query_as(concat!(
            "UPDATE invitations SET accepted_at=clock_timestamp() ",
            "WHERE id=$1 AND organization_id=$2 AND email=$3 AND token_hash=$4 AND ",
            pending_invitation_predicate!(),
            " RETURNING is_admin,invited_by_user_id,email",
        ))
        .bind(id.into_uuid())
        .bind(self.work.organization)
        .bind(email)
        .bind(token_hash(token))
        .fetch_optional(&mut *self.work.tx)
        .await
        .map_err(storage)?;
        let (is_admin, invited_by, invitee_email) = accepted.ok_or(Error::Forbidden)?;
        sqlx::query(
            r"
            INSERT INTO memberships(organization_id,user_id,is_admin)
            VALUES($1,$2,$3)
            ON CONFLICT(organization_id,user_id) DO NOTHING
            ",
        )
        .bind(self.work.organization)
        .bind(actor.user_id.into_uuid())
        .bind(is_admin)
        .execute(&mut *self.work.tx)
        .await
        .map_err(storage)?;
        Ok((
            Box::new(self.work),
            application::invitations::AcceptedInvitation {
                invited_by: invited_by.into(),
                invitee_email,
                is_admin,
            },
        ))
    }
}

/// Prepare and commit the newest token hash before independent SMTP delivery.
/// Retries may duplicate messages and replace an earlier token; SMTP is not
/// atomic with the database and inactive invitations are silently skipped.
///
/// # Errors
/// Propagates preparation and delivery failures for River retry handling.
pub(crate) async fn deliver_invitation(
    db: &Database,
    secrets: &dyn application::Secrets,
    mail: &dyn application::invitations::InvitationMailer,
    organization: Uuid,
    invitation: Uuid,
) -> Result<(), Error> {
    let token = secrets.token();
    if let Some(email) = db
        .prepare_invitation_delivery(organization, invitation, &token)
        .await?
    {
        mail.send_invitation(&email, organization.into(), invitation.into(), &token)
            .await?;
    }
    Ok(())
}
