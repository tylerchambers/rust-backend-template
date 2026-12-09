use super::{
    Database,
    authentication::{admit_budget, lock_mailboxes},
    authority::{Prechecked, live_email, lock_actor},
    transaction::TenantWork,
};
use application::Actor;
use application::authority::{PrecheckedAuthority, UsersLockedAdminAuthority};
use application::invitations::{
    AcceptedInvitation, AuthorizedInvitationIssue, AuthorizedInvitationTransaction,
    InvitationDelivery, InvitationTransaction, InvitationUnitOfWork, ReceivedInvitation,
};
use application::transaction::{NotifyingTenantTransaction, TenantTransaction};
use domain::{EmailAddress, Error, InvitationId, InvitationOutcome, OrganizationId};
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
    /// Issue a mailbox sign-in challenge only while the invitation is deliverable.
    ///
    /// # Errors
    /// Propagates challenge admission and storage failures; inactive offers return `None`.
    pub async fn prepare_invitation_delivery(
        &self,
        org: Uuid,
        id: Uuid,
        secrets: &dyn application::Secrets,
    ) -> Result<Option<InvitationDelivery>, Error> {
        let mut tx = self.begin_tenant(org).await.map_err(storage)?;
        // Hold the same organization lock as the archive/restore protocol before
        // changing an invitation. A queued delivery must survive a temporary archive.
        let archived: Option<bool> =
            sqlx::query_scalar("SELECT archived FROM organizations WHERE id=$1 FOR SHARE")
                .bind(org)
                .fetch_optional(&mut *tx)
                .await
                .map_err(storage)?;
        if archived != Some(false) {
            if archived == Some(true) {
                sqlx::query(concat!(
                    "UPDATE invitations SET delivery_deferred=true WHERE organization_id=$1 AND id=$2 AND ",
                    pending_invitation_predicate!(),
                ))
                .bind(org)
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(storage)?;
            }
            tx.commit().await.map_err(storage)?;
            return Ok(None);
        }
        let Some(email): Option<String> = sqlx::query_scalar(concat!(
            "SELECT email FROM invitations WHERE id=$1 AND organization_id=$2 AND ",
            pending_invitation_predicate!(),
        ))
        .bind(id)
        .bind(org)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?
        else {
            return Ok(None);
        };
        lock_mailboxes(&mut tx, &email, None).await?;
        let Some((organization_name, inviter_name)): Option<(String, String)> =
            sqlx::query_as(concat!(
                "SELECT o.name,COALESCE(inviter.email,'A former administrator') ",
                "FROM invitations i JOIN organizations o ON o.id=i.organization_id ",
                "JOIN users inviter ON inviter.id=i.invited_by_user_id ",
                "WHERE i.id=$1 AND i.organization_id=$2 AND ",
                pending_invitation_predicate!(),
                " AND NOT EXISTS (SELECT 1 FROM users u WHERE u.email=i.email AND u.disabled) ",
                "FOR UPDATE OF i",
            ))
            .bind(id)
            .bind(org)
            .fetch_optional(&mut *tx)
            .await
            .map_err(storage)?
        else {
            return Ok(None);
        };
        let (challenge, audience) = match self.store_login_challenge(&mut tx, &email, secrets).await
        {
            Err(Error::RateLimited) => {
                tx.commit().await.map_err(storage)?;
                return Err(Error::RateLimited);
            }
            result => result?,
        };
        tx.commit().await.map_err(storage)?;
        Ok(Some(InvitationDelivery {
            email,
            organization_name,
            inviter_name,
            audience,
            challenge,
        }))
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
        recipient_scope(&mut tx, actor).await?;
        let rows = sqlx::query_as::<_, (Uuid, Uuid, String, String, bool, jiff_sqlx::Timestamp)>(
            "SELECT i.id,i.organization_id,i.organization_name,
                    COALESCE(inviter.email,'A former administrator'),i.is_admin,i.expires_at
             FROM pending_mailbox_invitations i JOIN users inviter ON inviter.id=i.invited_by_user_id
             WHERE ($1::uuid IS NULL OR i.id>$1) ORDER BY i.id LIMIT 50",
        )
        .bind(after.map(InvitationId::into_uuid))
        .fetch_all(&mut *tx)
        .await
        .map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(rows
            .into_iter()
            .map(
                |(id, org, organization_name, inviter_name, is_admin, expires_at)| {
                    ReceivedInvitation {
                        id: id.into(),
                        organization_id: org.into(),
                        organization_name,
                        inviter_name,
                        is_admin,
                        expires_at: expires_at.to_jiff(),
                    }
                },
            )
            .collect())
    }

    async fn accept_invitation(
        &self,
        actor: &Actor,
        id: InvitationId,
    ) -> Result<(Box<dyn NotifyingTenantTransaction>, AcceptedInvitation), Error> {
        let (mut work, email) = self
            .claim_recipient_offer(actor, id, InvitationOutcome::Accepted)
            .await?;
        let (is_admin, invited_by, invitee_email): (bool, Uuid, String) = sqlx::query_as(concat!(
            "UPDATE invitations SET accepted_at=clock_timestamp() ",
            "WHERE id=$1 AND organization_id=$2 AND email=$3 AND ",
            pending_invitation_predicate!(),
            " RETURNING is_admin,invited_by_user_id,email",
        ))
        .bind(id.into_uuid())
        .bind(work.organization)
        .bind(email)
        .fetch_optional(&mut *work.tx)
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)?;
        sqlx::query(
            "INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,$3)
             ON CONFLICT(organization_id,user_id) DO NOTHING",
        )
        .bind(work.organization)
        .bind(actor.user_id.into_uuid())
        .bind(is_admin)
        .execute(&mut *work.tx)
        .await
        .map_err(storage)?;
        let accepted = AcceptedInvitation {
            organization: work.organization.into(),
            invited_by: invited_by.into(),
            invitee_email,
            is_admin,
        };
        Ok((Box::new(work), accepted))
    }

    async fn decline_invitation(
        &self,
        actor: &Actor,
        id: InvitationId,
    ) -> Result<Box<dyn TenantTransaction>, Error> {
        let (mut work, email) = self
            .claim_recipient_offer(actor, id, InvitationOutcome::Declined)
            .await?;
        let changed = sqlx::query(concat!(
            "UPDATE invitations SET declined_at=clock_timestamp() ",
            "WHERE id=$1 AND organization_id=$2 AND email=$3 AND ",
            pending_invitation_predicate!()
        ))
        .bind(id.into_uuid())
        .bind(work.organization)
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

impl Database {
    async fn claim_recipient_offer(
        &self,
        actor: &Actor,
        id: InvitationId,
        outcome: InvitationOutcome,
    ) -> Result<(TenantWork, String), Error> {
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
        // Claim and dismiss the original notice while the verified mailbox can
        // still see it. Failure of the subsequent invitation transition (including
        // expiry), membership, or audit rolls the claim back in this transaction.
        sqlx::query(
            "SELECT set_config('app.invitation_recipient',$1,true),
                    set_config('app.notification_user_id',$2,true)",
        )
        .bind(&email)
        .bind(actor.user_id.to_string())
        .execute(&mut *work.tx)
        .await
        .map_err(storage)?;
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
        .bind(id.into_uuid())
        .bind(organization)
        .bind(actor.user_id.into_uuid())
        .bind(outcome.as_str())
        .execute(&mut *work.tx)
        .await
        .map_err(storage)?;
        if claimed.rows_affected() != 1 {
            return Err(Error::NotFound);
        }
        Ok((work, email))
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

impl TenantWork {
    async fn enqueue_invitation_delivery(
        &mut self,
        invitation_id: Uuid,
        correlation_id: Uuid,
    ) -> Result<(), Error> {
        self.db
            .jobs
            .insert(crate::river::jobs::InvitationEmail {
                correlation_id,
                organization_id: self.organization,
                invitation_id,
            })
            .opts(riverqueue::InsertOpts::default().with_max_attempts(5))
            .tx(&mut self.tx)
            .await
            .map_err(|_| Error::Unavailable)?;
        Ok(())
    }

    pub(super) async fn resume_invitation_delivery(
        &mut self,
        correlation_id: Uuid,
    ) -> Result<(), Error> {
        let deferred: Vec<Uuid> = sqlx::query_scalar(concat!(
            "UPDATE invitations SET delivery_deferred=false WHERE organization_id=$1 ",
            "AND delivery_deferred AND ",
            pending_invitation_predicate!(),
            " RETURNING id"
        ))
        .bind(self.organization)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(storage)?;
        for id in deferred {
            self.enqueue_invitation_delivery(id, correlation_id).await?;
        }
        Ok(())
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
                id,organization_id,invited_by_user_id,email,is_admin,expires_at
            ) VALUES($1,$2,$3,$4,$5,$6)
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
        work.enqueue_invitation_delivery(id.into_uuid(), correlation_id)
            .await?;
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
}

/// Commit the shared sign-in challenge before SMTP. A delivery retry may send
/// a newer challenge, but never changes invitation terms or grants membership.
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
    if let Some(delivery) = db
        .prepare_invitation_delivery(organization, invitation, secrets)
        .await?
    {
        mail.send_invitation(&delivery).await?;
    }
    Ok(())
}
