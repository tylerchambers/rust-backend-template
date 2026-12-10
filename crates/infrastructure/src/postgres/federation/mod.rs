//! The only side effect here is PostgreSQL. The callback has already spent its
//! attempt and completed remote verification before opening this transaction.
mod admin;
mod mailbox;
mod work;

use super::{Database, sessions::live_session_predicate, transaction::select_tenant};
use crate::crypto::token_hash;
use application::{
    Actor, Secrets,
    authentication::{LoginAudience, LoginChallenge},
    federation::{
        CallbackDecision, FederationOutcome, FederationRepository, Finalize, LinkedMethod,
        MailboxIntent, PendingIdentity, SessionOrigin, WorkAction,
    },
    federation_flow::{Connection, Purpose},
};
use async_trait::async_trait;
use domain::{EmailAddress, Error, OrganizationId, UserId};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

type Tx<'a> = Transaction<'a, Postgres>;
fn storage(error: sqlx::Error) -> Error {
    if error
        .as_database_error()
        .is_some_and(sqlx::error::DatabaseError::is_unique_violation)
    {
        Error::Conflict
    } else {
        super::errors::unavailable(error, "federation")
    }
}
async fn account_lock(tx: &mut Tx<'_>, user: Uuid) -> Result<(), Error> {
    sqlx::query("SELECT id FROM users WHERE id=$1 AND NOT disabled FOR UPDATE")
        .bind(user)
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?
        .ok_or(Error::Unauthenticated)?;
    Ok(())
}
async fn local_actor(tx: &mut Tx<'_>, a: &Actor) -> Result<String, Error> {
    account_lock(tx, a.user_id.into_uuid()).await?;
    sqlx::query("SELECT id FROM sessions WHERE id=$1 AND user_id=$2 FOR SHARE")
        .bind(a.session_id.into_uuid())
        .bind(a.user_id.into_uuid())
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?
        .ok_or(Error::Unauthenticated)?;
    live_local(tx, a).await
}
async fn live_local(tx: &mut Tx<'_>, a: &Actor) -> Result<String, Error> {
    let (email, global): (String, bool) = sqlx::query_as(concat!(
        "SELECT u.email,s.work_organization_id IS NULL FROM users u JOIN sessions s ON u.id=s.user_id
         WHERE s.id=$1 AND u.id=$2 AND ",
        live_session_predicate!("s.","u.")
    ))
        .bind(a.session_id.into_uuid())
        .bind(a.user_id.into_uuid())
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?
        .ok_or(Error::Unauthenticated)?;
    if !global {
        return Err(Error::Forbidden);
    }
    Ok(email)
}
async fn lock_org(tx: &mut Tx<'_>, org: Uuid) -> Result<(), Error> {
    select_tenant(tx, org).await.map_err(storage)?;
    sqlx::query("SELECT id FROM organizations WHERE id=$1 AND NOT archived FOR UPDATE")
        .bind(org)
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?
        .ok_or(Error::Forbidden)?;
    Ok(())
}
async fn audit(
    tx: &mut Tx<'_>,
    connection: &str,
    action: &str,
    org: Option<Uuid>,
    user: Option<Uuid>,
    target: Option<Uuid>,
    correlation: Uuid,
) -> Result<(), Error> {
    sqlx::query(
            "INSERT INTO federation_audit(connection_id,action,organization_id,user_id,target_user_id,correlation_id)
            VALUES($1,$2,$3,$4,$5,$6)",
        )
        .bind(connection)
        .bind(action)
        .bind(org)
        .bind(user)
        .bind(target)
        .bind(correlation)
        .execute(&mut **tx)
        .await
        .map_err(storage)?;
    Ok(())
}
async fn check_registration(tx: &mut Tx<'_>, c: &Connection) -> Result<(), Error> {
    sqlx::query(
        "SELECT id
            FROM federation_connections
            WHERE id=$1
            AND namespace=$2
            AND organization_id IS NOT DISTINCT FROM $3",
    )
    .bind(&c.id)
    .bind(&c.namespace)
    .bind(c.organization.map(OrganizationId::into_uuid))
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?
    .ok_or(Error::Conflict)?;
    Ok(())
}
async fn anchor(tx: &mut Tx<'_>, user: Uuid) -> Result<(), Error> {
    sqlx::query("INSERT INTO federation_accounts(user_id) VALUES($1) ON CONFLICT DO NOTHING")
        .bind(user)
        .execute(&mut **tx)
        .await
        .map_err(storage)?;
    Ok(())
}
async fn link_public(
    tx: &mut Tx<'_>,
    user: Uuid,
    connection: &str,
    namespace: &str,
    subject: &str,
    label: Option<&str>,
) -> Result<(), Error> {
    anchor(tx, user).await?;
    sqlx::query(
        "INSERT INTO public_identity_links(user_id,connection_id,namespace,subject,label)
            VALUES($1,$2,$3,$4,$5)",
    )
    .bind(user)
    .bind(connection)
    .bind(namespace)
    .bind(subject)
    .bind(label)
    .execute(&mut **tx)
    .await
    .map_err(storage)?;
    Ok(())
}
async fn issue(
    tx: &mut Tx<'_>,
    c: &Finalize<'_>,
    user: Uuid,
    origin: SessionOrigin,
) -> Result<Actor, Error> {
    let (public_link, organization) = match origin {
        SessionOrigin::Public(id) => (Some(id), None),
        SessionOrigin::Work { organization, .. } => (None, Some(organization.into_uuid())),
    };
    let id = Uuid::now_v7();
    sqlx::query(
            "INSERT INTO sessions(id,user_id,token_hash,device_label,country_code,work_organization_id,public_link_id,expires_at)
            VALUES($1,$2,$3,$4,$5,$6,$7,clock_timestamp()+CASE WHEN $6::uuid IS NULL THEN interval '7 days' ELSE interval '8 hours' END)",
        )
        .bind(id)
        .bind(user)
        .bind(token_hash(c.session_token))
        .bind(c.details.device_label)
        .bind(c.details.country_code)
        .bind(organization)
        .bind(public_link)
        .execute(&mut **tx)
        .await
        .map_err(storage)?;
    Ok(Actor {
        user_id: user.into(),
        session_id: id.into(),
        correlation_id: c.correlation,
    })
}
async fn resolve_subject(
    tx: &mut Tx<'_>,
    c: &Finalize<'_>,
) -> Result<Option<(Uuid, UserId)>, Error> {
    let row: Option<(Uuid, Uuid)> = if let Some(org) = c.connection.organization {
        lock_org(tx, org.into_uuid()).await?;
        if c.purpose != Purpose::Test {
            work::allowed_connection(tx, org.into_uuid(), &c.connection.id).await?;
        }
        sqlx::query_as(
            "SELECT id,user_id
            FROM work_bindings
            WHERE organization_id=$1
            AND connection_id=$2
            AND subject=$3",
        )
        .bind(org.into_uuid())
        .bind(&c.connection.id)
        .bind(&c.identity.subject)
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?
    } else {
        sqlx::query_as(
            "SELECT id,user_id FROM public_identity_links WHERE namespace=$1 AND subject=$2",
        )
        .bind(&c.identity.namespace)
        .bind(&c.identity.subject)
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?
    };
    Ok(row.map(|(id, user)| (id, user.into())))
}
async fn apply(
    tx: &mut Tx<'_>,
    c: &Finalize<'_>,
    decision: CallbackDecision<'_>,
) -> Result<(FederationOutcome, &'static str), Error> {
    match decision {
        CallbackDecision::Pending => mailbox::create_pending(tx, c).await,
        CallbackDecision::Link(a) => {
            local_actor(tx, a).await?;
            link_public(
                tx,
                a.user_id.into_uuid(),
                &c.connection.id,
                &c.identity.namespace,
                &c.identity.subject,
                c.identity.label.as_deref(),
            )
            .await?;
            Ok((FederationOutcome::Linked, "linked"))
        }
        CallbackDecision::Work(a, org, action) => {
            work::prove(tx, c, org.into_uuid(), a, action).await
        }
        CallbackDecision::Issue(user, origin) => {
            account_lock(tx, user.into_uuid()).await?;
            if let SessionOrigin::Public(id) = origin {
                // Disconnect may have won while acquiring the identity lock.
                sqlx::query("SELECT id FROM public_identity_links WHERE id=$1 AND user_id=$2")
                    .bind(id)
                    .bind(user.into_uuid())
                    .fetch_optional(&mut **tx)
                    .await
                    .map_err(storage)?
                    .ok_or(Error::Conflict)?;
            }
            let a = issue(tx, c, user.into_uuid(), origin).await?;
            if let SessionOrigin::Work {
                organization,
                binding,
            } = origin
            {
                work::attach(
                    tx,
                    organization.into_uuid(),
                    &c.connection.id,
                    binding,
                    &a,
                    false,
                )
                .await?;
            }
            Ok((FederationOutcome::Issued(a), "signed_in"))
        }
    }
}
#[async_trait]
impl FederationRepository for Database {
    async fn register_connection(&self, c: &Connection) -> Result<(), Error> {
        let mut tx = self.begin("federation").await?;
        sqlx::query(
            "INSERT INTO federation_connections(id,namespace,organization_id)
            VALUES($1,$2,$3)
            ON CONFLICT(id) DO NOTHING",
        )
        .bind(&c.id)
        .bind(&c.namespace)
        .bind(c.organization.map(OrganizationId::into_uuid))
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        check_registration(&mut tx, c).await?;
        tx.commit().await.map_err(storage)
    }
    async fn finalize(&self, c: Finalize<'_>) -> Result<FederationOutcome, Error> {
        let mut tx = self.begin("federation").await?;
        check_registration(&mut tx, c.connection).await?;
        let known = resolve_subject(&mut tx, &c).await?;
        let (outcome, action) = apply(&mut tx, &c, c.decide(known)?).await?;
        let actor = match &outcome {
            FederationOutcome::Issued(a) => Some(a),
            _ => c.actor,
        };
        audit(
            &mut tx,
            &c.connection.id,
            action,
            c.connection.organization.map(OrganizationId::into_uuid),
            actor.map(|a| a.user_id.into_uuid()),
            None,
            c.correlation,
        )
        .await?;
        if let (Some(org), Some(a)) = (c.connection.organization, actor) {
            let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id=$1")
                .bind(a.user_id.into_uuid())
                .fetch_one(&mut *tx)
                .await
                .map_err(storage)?;
            work::eligible(&mut tx, org.into_uuid(), a.user_id.into_uuid(), &email).await?;
        }
        if let Some(a) = c.actor {
            if let Some(i) = c.mailbox_intent() {
                mailbox::consume(&mut tx, a, i, Some(c.browser)).await?;
            }
            live_local(&mut tx, a).await?;
        }
        check_deadline(&mut tx, jiff_sqlx::Timestamp::from(c.expires_at)).await?;
        tx.commit().await.map_err(storage)?;
        Ok(outcome)
    }
    async fn methods(&self, a: &Actor) -> Result<Vec<LinkedMethod>, Error> {
        let mut tx = self.begin("federation").await?;
        local_actor(&mut tx, a).await?;
        let rows: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
            "SELECT id,connection_id,label
            FROM public_identity_links
            WHERE user_id=$1 ORDER BY connection_id",
        )
        .bind(a.user_id.into_uuid())
        .fetch_all(&mut *tx)
        .await
        .map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(rows
            .into_iter()
            .map(|(id, connection_id, label)| LinkedMethod {
                id,
                connection_id,
                label,
            })
            .collect())
    }
    async fn disconnect(&self, a: &Actor, link: Uuid) -> Result<(), Error> {
        let mut tx = self.begin("federation").await?;
        local_actor(&mut tx, a).await?;
        let c: String = sqlx::query_scalar(
            "DELETE FROM public_identity_links WHERE id=$1 AND user_id=$2 RETURNING connection_id",
        )
        .bind(link)
        .bind(a.user_id.into_uuid())
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)?;
        audit(
            &mut tx,
            &c,
            "disconnected",
            None,
            Some(a.user_id.into_uuid()),
            None,
            a.correlation_id,
        )
        .await?;
        mailbox::consume(&mut tx, a, MailboxIntent::Disconnect(link), None).await?;
        live_local(&mut tx, a).await?;
        tx.commit().await.map_err(storage)
    }
    async fn pending(&self, id: Uuid, browser: &str) -> Result<PendingIdentity, Error> {
        let (connection_id, label) = sqlx::query_as(
            "SELECT connection_id, coalesce(nullif(trim(label), ''), subject)
            FROM pending_federation_links
            WHERE id=$1
            AND browser_hash=$2
            AND expires_at>clock_timestamp()",
        )
        .bind(id)
        .bind(token_hash(browser))
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)?;
        Ok(PendingIdentity {
            connection_id,
            label,
        })
    }
    async fn confirm_pending(&self, id: Uuid, browser: &str, a: &Actor) -> Result<(), Error> {
        mailbox::confirm(self, id, browser, a).await
    }
    async fn issue_mailbox(
        &self,
        a: Option<&Actor>,
        intent: MailboxIntent<'_>,
        email: &EmailAddress,
        browser: &str,
        secrets: &dyn Secrets,
    ) -> Result<(LoginChallenge, LoginAudience), Error> {
        mailbox::request(self, a, intent, email, browser, secrets).await
    }
    async fn required_connection(&self, org: OrganizationId) -> Result<Option<String>, Error> {
        let mut tx = self.begin_tenant(org.into_uuid()).await.map_err(storage)?;
        let value = admin::current(&mut tx, org.into_uuid()).await?;
        tx.commit().await.map_err(storage)?;
        Ok(value)
    }
    async fn set_policy(
        &self,
        a: &Actor,
        org: OrganizationId,
        c: Option<&str>,
    ) -> Result<(), Error> {
        admin::policy(self, a, org.into_uuid(), c).await
    }
    async fn reset_binding(
        &self,
        a: &Actor,
        org: OrganizationId,
        member: UserId,
        c: &str,
    ) -> Result<(), Error> {
        admin::reset(self, a, org.into_uuid(), member.into_uuid(), c).await
    }
    async fn recover_policy(
        &self,
        token: &str,
        org: OrganizationId,
        reason: &str,
        correlation: Uuid,
    ) -> Result<(), Error> {
        admin::recover(self, token, org.into_uuid(), reason, correlation).await
    }
}
async fn check_deadline(tx: &mut Tx<'_>, deadline: jiff_sqlx::Timestamp) -> Result<(), Error> {
    let valid: bool = sqlx::query_scalar("SELECT $1::timestamptz>clock_timestamp()")
        .bind(deadline)
        .fetch_one(&mut **tx)
        .await
        .map_err(storage)?;
    if valid {
        Ok(())
    } else {
        Err(Error::Unauthenticated)
    }
}
