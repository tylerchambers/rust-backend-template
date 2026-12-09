use super::{Database, authentication::admit_budget};
use application::{Secrets, operator_auth::OperatorRepository, platform::PlatformOperator};
use async_trait::async_trait;
use domain::{Error, OperatorId};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

fn storage(error: sqlx::Error) -> Error {
    match error
        .as_database_error()
        .and_then(sqlx::error::DatabaseError::code)
        .as_deref()
    {
        Some("OP401") => Error::Unauthenticated,
        Some("OP404") => Error::NotFound,
        Some("OP409") => Error::Conflict,
        _ => super::errors::unavailable(error, "operator_auth"),
    }
}

/// The database holds shared locks on the live session and operator until the
/// caller's transaction commits. A customer token cannot authenticate here.
pub(super) async fn authorize_operator(
    tx: &mut Transaction<'_, Postgres>,
    token: &str,
) -> Result<Uuid, Error> {
    sqlx::query_scalar::<_, Option<Uuid>>("SELECT public.authorize_operator($1)")
        .bind(token)
        .fetch_one(&mut **tx)
        .await
        .map_err(storage)?
        .ok_or(Error::Unauthenticated)
}

#[expect(
    clippy::too_many_arguments,
    reason = "All event dimensions are required by the audit contract"
)]
pub(super) async fn append_operator_audit(
    tx: &mut Transaction<'_, Postgres>,
    token: &str,
    action: &str,
    resource_type: &str,
    target_id: Uuid,
    organization: Option<Uuid>,
    correlation: Uuid,
    reason: &str,
    reviewed_version: Option<i64>,
) -> Result<(), Error> {
    sqlx::query("SELECT public.append_operator_audit($1,$2,$3,$4,$5,$6,$7,$8)")
        .bind(token)
        .bind(action)
        .bind(resource_type)
        .bind(target_id)
        .bind(organization)
        .bind(correlation)
        .bind(reason)
        .bind(reviewed_version)
        .execute(&mut **tx)
        .await
        .map_err(storage)?;
    Ok(())
}

impl Database {
    fn operator_code_tag(&self, email: &str, code: &str) -> ring::hmac::Tag {
        let mut mac = ring::hmac::Context::with_key(&self.login_code_key);
        mac.update(b"platform-operator-code-v1\0");
        mac.update(email.as_bytes());
        mac.update(&[0]);
        mac.update(code.as_bytes());
        mac.sign()
    }
}

#[async_trait]
impl OperatorRepository for Database {
    async fn issue_code(
        &self,
        email: &str,
        secrets: &dyn Secrets,
    ) -> Result<Option<String>, Error> {
        // Charge both known and unknown mailboxes identically. The debit persists
        // even if there is no operator, code consumption fails, or SMTP is down.
        admit_budget(&self.pool, &format!("operator-request:{email}"), 5).await?;
        let issuer = self.operator_issuer.as_ref().ok_or(Error::Unavailable)?;
        loop {
            let code = secrets.login_code();
            let deliver =
                sqlx::query_scalar::<_, Option<bool>>("SELECT public.issue_operator_code($1,$2)")
                    .bind(email)
                    .bind(self.operator_code_tag(email, &code).as_ref())
                    .fetch_one(issuer)
                    .await
                    .map_err(storage)?;
            if let Some(deliver) = deliver {
                return Ok(deliver.then_some(code));
            }
        }
    }

    async fn consume_code(&self, email: &str, code: &str, session: &str) -> Result<(), Error> {
        admit_budget(&self.pool, &format!("operator-confirm:{email}"), 5).await?;
        let issuer = self.operator_issuer.as_ref().ok_or(Error::Unavailable)?;
        let accepted: bool = sqlx::query_scalar("SELECT public.consume_operator_code($1,$2,$3)")
            .bind(email)
            .bind(self.operator_code_tag(email, code).as_ref())
            .bind(&Sha256::digest(session.as_bytes())[..])
            .fetch_one(issuer)
            .await
            .map_err(storage)?;
        if !accepted {
            return Err(Error::Unauthenticated);
        }
        Ok(())
    }

    async fn current_operator(&self, token: &str) -> Result<PlatformOperator, Error> {
        let (id, email, created_at) = sqlx::query_as::<_, (Uuid, String, jiff_sqlx::Timestamp)>(
            "SELECT id,email,created_at FROM public.current_platform_operator($1)",
        )
        .bind(token)
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?
        .ok_or(Error::Unauthenticated)?;
        Ok(PlatformOperator {
            id: OperatorId::from(id),
            email,
            revoked: false,
            created_at: created_at.to_jiff(),
        })
    }

    async fn logout_operator(&self, token: &str) -> Result<(), Error> {
        let removed: bool = sqlx::query_scalar("SELECT public.logout_platform_operator($1)")
            .bind(token)
            .fetch_one(&self.pool)
            .await
            .map_err(storage)?;
        if !removed {
            return Err(Error::Unauthenticated);
        }
        Ok(())
    }

    async fn provision_operator(
        &self,
        token: &str,
        email: &str,
        correlation: Uuid,
        reason: &str,
    ) -> Result<(), Error> {
        sqlx::query("SELECT public.provision_platform_operator($1,$2,$3,$4)")
            .bind(token)
            .bind(email)
            .bind(correlation)
            .bind(reason)
            .execute(&self.pool)
            .await
            .map_err(storage)?;
        Ok(())
    }

    async fn revoke_operator(
        &self,
        token: &str,
        target: OperatorId,
        correlation: Uuid,
        reason: &str,
    ) -> Result<(), Error> {
        sqlx::query("SELECT public.revoke_platform_operator($1,$2,$3,$4)")
            .bind(token)
            .bind(target.into_uuid())
            .bind(correlation)
            .bind(reason)
            .execute(&self.pool)
            .await
            .map_err(storage)?;
        Ok(())
    }
}
