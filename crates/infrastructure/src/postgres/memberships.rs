use super::{invitations::pending_invitation_predicate, transaction::TenantWork};
use application::memberships::MembershipRepository;
use async_trait::async_trait;
use domain::{Error, InvitationId, UserId};
use uuid::Uuid;
fn storage(error: sqlx::Error) -> Error {
    super::errors::unavailable(error, "memberships")
}
#[async_trait]
impl MembershipRepository for TenantWork {
    async fn retire_sessions(&mut self, user: UserId) -> Result<(), Error> {
        // lock_users already serialized with login's identity upsert. This
        // fresh statement sees sessions from every login that committed first.
        sqlx::query("UPDATE sessions SET revoked_at=clock_timestamp() WHERE user_id=$1 AND revoked_at IS NULL")
            .bind(user.into_uuid()).execute(&mut *self.tx).await.map_err(storage)?;
        Ok(())
    }
    async fn remove_member(&mut self, user: UserId) -> Result<(), Error> {
        sqlx::query("DELETE FROM memberships WHERE user_id=$1 AND organization_id=$2")
            .bind(user.into_uuid())
            .bind(self.organization)
            .execute(&mut *self.tx)
            .await
            .map_err(storage)?;
        Ok(())
    }
    async fn revoke_pending_invitations(
        &mut self,
        user: UserId,
    ) -> Result<Vec<InvitationId>, Error> {
        let mut ids: Vec<Uuid> = sqlx::query_scalar(concat!(
            "UPDATE invitations SET revoked_at = clock_timestamp() ",
            "WHERE organization_id = $1 ",
            "AND email = (SELECT email FROM users WHERE id = $2) AND ",
            pending_invitation_predicate!(),
            " RETURNING id",
        ))
        .bind(self.organization)
        .bind(user.into_uuid())
        .fetch_all(&mut *self.tx)
        .await
        .map_err(storage)?;
        ids.sort_unstable();
        Ok(ids.into_iter().map(InvitationId::from).collect())
    }
    async fn member_is_admin(&mut self, user: UserId) -> Result<bool, Error> {
        sqlx::query_scalar(
            "SELECT is_admin FROM memberships WHERE organization_id=$1 AND user_id=$2",
        )
        .bind(self.organization)
        .bind(user.into_uuid())
        .fetch_optional(&mut *self.tx)
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)
    }
    async fn has_other_active_admin(&mut self, excluded: UserId) -> Result<bool, Error> {
        sqlx::query_scalar(
            r"
            SELECT EXISTS(
                SELECT 1
                FROM memberships m
                JOIN users u ON u.id = m.user_id
                WHERE m.organization_id = $1
                  AND m.is_admin
                  AND m.user_id <> $2
                  AND NOT u.disabled
            )
            ",
        )
        .bind(self.organization)
        .bind(excluded.into_uuid())
        .fetch_one(&mut *self.tx)
        .await
        .map_err(storage)
    }
    async fn set_admin(&mut self, user: UserId, is_admin: bool) -> Result<(), Error> {
        sqlx::query("UPDATE memberships SET is_admin=$1,version=version+1 WHERE organization_id=$2 AND user_id=$3")
            .bind(is_admin)
            .bind(self.organization)
            .bind(user.into_uuid())
            .execute(&mut *self.tx)
            .await
            .map_err(storage)?;
        Ok(())
    }
}
