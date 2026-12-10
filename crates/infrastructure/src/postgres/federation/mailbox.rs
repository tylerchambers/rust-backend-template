use super::{
    Actor, Database, EmailAddress, Error, FederationOutcome, Finalize, LoginAudience,
    LoginChallenge, MailboxIntent, Secrets, Tx, Uuid, audit, check_deadline, link_public,
    live_local, local_actor, lock_org, storage, token_hash, work,
};
use crate::postgres::authentication::lock_mailboxes;

pub(super) async fn create_pending(
    tx: &mut Tx<'_>,
    c: &Finalize<'_>,
) -> Result<(FederationOutcome, &'static str), Error> {
    let id = sqlx::query_scalar(
        "INSERT INTO pending_federation_links(browser_hash,connection_id,subject,label)
            VALUES($1,$2,$3,$4)
            RETURNING id",
    )
    .bind(token_hash(c.browser))
    .bind(&c.connection.id)
    .bind(&c.identity.subject)
    .bind(&c.identity.label)
    .fetch_one(&mut **tx)
    .await
    .map_err(storage)?;
    Ok((FederationOutcome::Pending(id), "pending"))
}
pub(super) async fn request(
    db: &Database,
    actor: Option<&Actor>,
    intent: MailboxIntent<'_>,
    email: &EmailAddress,
    browser: &str,
    secrets: &dyn Secrets,
) -> Result<(LoginChallenge, LoginAudience), Error> {
    if browser.is_empty() {
        return Err(Error::Invalid);
    }
    let email = email.as_str();
    let mut tx = db.begin("federation").await?;
    lock_mailboxes(&mut tx, email, None).await?;
    if let Some(a) = actor {
        if local_actor(&mut tx, a).await? != email {
            return Err(Error::Forbidden);
        }
    } else if !matches!(intent, MailboxIntent::Pending(_)) {
        return Err(Error::Forbidden);
    }
    match intent {
        MailboxIntent::Pending(id) => {
            sqlx::query(
                "SELECT id
            FROM pending_federation_links
            WHERE id=$1
            AND browser_hash=$2
            AND expires_at>clock_timestamp()",
            )
            .bind(id)
            .bind(token_hash(browser))
            .fetch_optional(&mut *tx)
            .await
            .map_err(storage)?
            .ok_or(Error::NotFound)?;
        }
        MailboxIntent::Disconnect(link) => {
            sqlx::query("SELECT id FROM public_identity_links WHERE id=$1 AND user_id=$2")
                .bind(link)
                .bind(actor.map(|a| a.user_id.into_uuid()))
                .fetch_optional(&mut *tx)
                .await
                .map_err(storage)?
                .ok_or(Error::NotFound)?;
        }
        MailboxIntent::Link(id) | MailboxIntent::Enroll(id) | MailboxIntent::Test(id) => {
            sqlx::query("SELECT id FROM federation_connections WHERE id=$1 AND (organization_id IS NULL)=$2")
        .bind(id)
        .bind(matches!(intent,MailboxIntent::Link(_)))
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)?;
        }
    }
    let challenge = match db.store_login_challenge(&mut tx, email, secrets).await {
        Ok(c) => c,
        Err(Error::RateLimited) => {
            tx.commit().await.map_err(storage)?;
            return Err(Error::RateLimited);
        }
        Err(e) => return Err(e),
    };
    let (purpose, target) = intent.key();
    sqlx::query(
            "INSERT INTO federation_mailbox_intents(challenge_hash,purpose,target,expected_user,browser_hash)
            VALUES($1,$2,$3,$4,$5)",
        )
        .bind(token_hash(&challenge.0.token))
        .bind(purpose)
        .bind(target)
        .bind(actor.map(|a|a.user_id.into_uuid()))
        .bind(token_hash(browser))
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
    tx.commit().await.map_err(storage)?;
    Ok(challenge)
}
pub(super) async fn consume(
    tx: &mut Tx<'_>,
    a: &Actor,
    intent: MailboxIntent<'_>,
    browser: Option<&str>,
) -> Result<(), Error> {
    let (purpose, target) = intent.key();
    let n = sqlx::query(
        "DELETE
            FROM federation_mailbox_intents
            WHERE purpose=$1
            AND target=$2
            AND session_id=$3
            AND (expected_user IS NULL OR expected_user=$4)
            AND ($5::bytea IS NULL OR browser_hash=$5)
            AND expires_at>clock_timestamp()",
    )
    .bind(purpose)
    .bind(target)
    .bind(a.session_id.into_uuid())
    .bind(a.user_id.into_uuid())
    .bind(browser.map(token_hash))
    .execute(&mut **tx)
    .await
    .map_err(storage)?
    .rows_affected();
    if n == 1 {
        Ok(())
    } else {
        Err(Error::RecentSignInRequired)
    }
}
#[derive(sqlx::FromRow)]
struct PendingRow {
    connection_id: String,
    organization_id: Option<Uuid>,
    namespace: String,
    subject: String,
    label: Option<String>,
    expires_at: jiff_sqlx::Timestamp,
}
pub(super) async fn confirm(
    db: &Database,
    id: Uuid,
    browser: &str,
    a: &Actor,
) -> Result<(), Error> {
    let mut tx = db.begin("federation").await?;
    let p: PendingRow = sqlx::query_as(
        "SELECT p.connection_id,c.organization_id,c.namespace,p.subject,p.label,p.expires_at
            FROM pending_federation_links p
            JOIN federation_connections c
            ON c.id=p.connection_id
            WHERE p.id=$1
            AND p.browser_hash=$2
            AND p.expires_at>clock_timestamp()",
    )
    .bind(id)
    .bind(token_hash(browser))
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage)?
    .ok_or(Error::NotFound)?;
    if let Some(org) = p.organization_id {
        lock_org(&mut tx, org).await?;
    }
    let email = local_actor(&mut tx, a).await?;
    sqlx::query("DELETE FROM pending_federation_links WHERE id=$1 RETURNING id")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)?;
    let action = if let Some(org) = p.organization_id {
        work::allowed_connection(&mut tx, org, &p.connection_id).await?;
        work::eligible(&mut tx, org, a.user_id.into_uuid(), &email).await?;
        let binding = work::enroll(
            &mut tx,
            org,
            a.user_id.into_uuid(),
            &p.connection_id,
            &p.namespace,
            &p.subject,
        )
        .await?;
        work::attach(&mut tx, org, &p.connection_id, binding, a, false).await?;
        "enrolled"
    } else {
        link_public(
            &mut tx,
            a.user_id.into_uuid(),
            &p.connection_id,
            &p.namespace,
            &p.subject,
            p.label.as_deref(),
        )
        .await?;
        "linked"
    };
    audit(
        &mut tx,
        &p.connection_id,
        action,
        p.organization_id,
        Some(a.user_id.into_uuid()),
        None,
        a.correlation_id,
    )
    .await?;
    if let Some(org) = p.organization_id {
        work::eligible(&mut tx, org, a.user_id.into_uuid(), &email).await?;
    }
    consume(&mut tx, a, MailboxIntent::Pending(id), Some(browser)).await?;
    live_local(&mut tx, a).await?;
    check_deadline(&mut tx, p.expires_at).await?;
    tx.commit().await.map_err(storage)
}
