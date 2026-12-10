use super::{
    Actor, Database, Error, Tx, Uuid, audit, check_deadline, live_local, local_actor, lock_org,
    storage,
};
use crate::postgres::operator_auth::{append_operator_audit, authorize_operator};
use jiff_sqlx::Timestamp;

pub(super) async fn current(tx: &mut Tx<'_>, org: Uuid) -> Result<Option<String>, Error> {
    sqlx::query_scalar(
        "SELECT connection_id FROM organization_sso_policies WHERE organization_id=$1",
    )
    .bind(org)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)
}
pub(super) async fn member_admin(tx: &mut Tx<'_>, org: Uuid, user: Uuid) -> Result<(), Error> {
    sqlx::query("SELECT user_id FROM memberships WHERE organization_id=$1 AND user_id=$2 AND is_admin FOR SHARE")
        .bind(org)
        .bind(user)
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?
        .ok_or(Error::Forbidden)?;
    Ok(())
}
async fn proof(
    tx: &mut Tx<'_>,
    org: Uuid,
    a: &Actor,
    c: &str,
    tested: bool,
) -> Result<Timestamp, Error> {
    sqlx::query_scalar(
        "SELECT expires_at
            FROM session_work_proofs
            WHERE session_id=$1
            AND user_id=$2
            AND organization_id=$3
            AND connection_id=$4
            AND (NOT $5 OR tested)
            AND expires_at>clock_timestamp()",
    )
    .bind(a.session_id.into_uuid())
    .bind(a.user_id.into_uuid())
    .bind(org)
    .bind(c)
    .bind(tested)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?
    .ok_or(Error::Forbidden)
}
struct Administration {
    current: Option<String>,
    local_until: Timestamp,
    work_until: Option<Timestamp>,
}
impl Administration {
    async fn authorize(tx: &mut Tx<'_>, a: &Actor, org: Uuid) -> Result<Self, Error> {
        lock_org(tx, org).await?;
        local_actor(tx, a).await?;
        member_admin(tx, org, a.user_id.into_uuid()).await?;
        let local_until = sqlx::query_scalar(
            "SELECT created_at+interval '10 minutes'
            FROM sessions
            WHERE id=$1
            AND public_link_id IS NULL
            AND created_at>clock_timestamp()-interval '10 minutes'",
        )
        .bind(a.session_id.into_uuid())
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?
        .ok_or(Error::RecentSignInRequired)?;
        let current = current(tx, org).await?;
        let work_until = if let Some(c) = current.as_deref() {
            Some(proof(tx, org, a, c, false).await?)
        } else {
            None
        };
        Ok(Self {
            current,
            local_until,
            work_until,
        })
    }
    async fn publish(self, mut tx: Tx<'_>, a: &Actor) -> Result<(), Error> {
        // The write itself may have revoked the reviewed proof (self-reset or
        // replacement); its locked deadline must nevertheless still be live.
        if let Some(exp) = self.work_until {
            check_deadline(&mut tx, exp).await?;
        }
        live_local(&mut tx, a).await?;
        check_deadline(&mut tx, self.local_until).await?;
        tx.commit().await.map_err(storage)
    }
}
async fn retire(tx: &mut Tx<'_>, org: Uuid, connection: &str) -> Result<(), Error> {
    sqlx::query("DELETE FROM session_work_proofs WHERE organization_id=$1 AND connection_id=$2")
        .bind(org)
        .bind(connection)
        .execute(&mut **tx)
        .await
        .map_err(storage)?;
    Ok(())
}
pub(super) async fn policy(
    db: &Database,
    a: &Actor,
    org: Uuid,
    requested: Option<&str>,
) -> Result<(), Error> {
    let mut tx = db.begin("federation").await?;
    let admin = Administration::authorize(&mut tx, a, org).await?;
    let (connection, action) = if let Some(c) = requested {
        proof(&mut tx, org, a, c, true).await?;
        sqlx::query(
            "INSERT INTO organization_sso_policies(organization_id,connection_id)
            VALUES($1,$2)
            ON CONFLICT(organization_id)
            DO UPDATE
            SET connection_id=EXCLUDED.connection_id",
        )
        .bind(org)
        .bind(c)
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        (c, "required")
    } else {
        let c = admin.current.as_deref().ok_or(Error::NotFound)?;
        sqlx::query("DELETE FROM organization_sso_policies WHERE organization_id=$1")
            .bind(org)
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        (c, "disabled")
    };
    if let Some(previous) = admin.current.as_deref().filter(|c| Some(*c) != requested) {
        retire(&mut tx, org, previous).await?;
    }
    audit(
        &mut tx,
        connection,
        action,
        Some(org),
        Some(a.user_id.into_uuid()),
        None,
        a.correlation_id,
    )
    .await?;
    if let Some(c) = requested {
        proof(&mut tx, org, a, c, true).await?;
    }
    admin.publish(tx, a).await
}
pub(super) async fn reset(
    db: &Database,
    a: &Actor,
    org: Uuid,
    member: Uuid,
    c: &str,
) -> Result<(), Error> {
    let mut tx = db.begin("federation").await?;
    let admin = Administration::authorize(&mut tx, a, org).await?;
    let removed = sqlx::query(
        "DELETE FROM work_bindings WHERE organization_id=$1 AND user_id=$2 AND connection_id=$3",
    )
    .bind(org)
    .bind(member)
    .bind(c)
    .execute(&mut *tx)
    .await
    .map_err(storage)?
    .rows_affected();
    if removed != 1 {
        return Err(Error::NotFound);
    }
    audit(
        &mut tx,
        c,
        "reset",
        Some(org),
        Some(a.user_id.into_uuid()),
        Some(member),
        a.correlation_id,
    )
    .await?;
    admin.publish(tx, a).await
}
pub(super) async fn recover(
    db: &Database,
    token: &str,
    org: Uuid,
    reason: &str,
    correlation: Uuid,
) -> Result<(), Error> {
    let reason = domain::AuditReason::parse(reason)?;
    let mut tx = db.begin("federation").await?;
    authorize_operator(&mut tx, token).await?;
    // Recovery must also work for archived organizations. It changes no membership,
    // binding, customer session, or other organization's policy.
    super::select_tenant(&mut tx, org).await.map_err(storage)?;
    sqlx::query("SELECT id FROM organizations WHERE id=$1 FOR UPDATE")
        .bind(org)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)?;
    let c: String = sqlx::query_scalar(
        "DELETE FROM organization_sso_policies WHERE organization_id=$1 RETURNING connection_id",
    )
    .bind(org)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage)?
    .ok_or(Error::NotFound)?;
    retire(&mut tx, org, &c).await?;
    audit(&mut tx, &c, "recovered", Some(org), None, None, correlation).await?;
    append_operator_audit(
        &mut tx,
        token,
        "organization.sso_recovered",
        "organization",
        org,
        Some(org),
        correlation,
        reason.as_str(),
        None,
    )
    .await?;
    authorize_operator(&mut tx, token).await?;
    tx.commit().await.map_err(storage)
}
