use super::transaction::{AuthorizedDiscoveryWork, DiscoveryWork, TenantWork};
use application::Actor;
use application::organizations::{
    AuthorizedDiscoveryTransaction, DiscoveryTransaction, MemberSummary, OrganizationChange,
    OrganizationRepository, OrganizationSummary,
};
use async_trait::async_trait;
use domain::{Error, OrganizationId, UserId};
use uuid::Uuid;
fn storage(error: sqlx::Error) -> Error {
    super::errors::unavailable(error, "organizations")
}

#[async_trait]
impl DiscoveryTransaction for DiscoveryWork {
    async fn authorize_discovery(
        mut self: Box<Self>,
        actor: &Actor,
    ) -> Result<Box<dyn AuthorizedDiscoveryTransaction>, Error> {
        super::authority::lock_actor(&mut self.tx, actor).await?;
        super::authority::live_email(&mut self.tx, actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        sqlx::query("SELECT set_config('app.discovery_user_id',$1,true)")
            .bind(actor.user_id.to_string())
            .execute(&mut *self.tx)
            .await
            .map_err(storage)?;
        Ok(Box::new(AuthorizedDiscoveryWork {
            tx: self.tx,
            user_id: actor.user_id,
        }))
    }
}

#[async_trait]
impl AuthorizedDiscoveryTransaction for AuthorizedDiscoveryWork {
    async fn list_organizations(
        &mut self,
        after: Option<OrganizationId>,
    ) -> Result<Vec<OrganizationSummary>, Error> {
        let rows: Vec<(Uuid, String, bool)> = sqlx::query_as(
            r"
            SELECT o.id,o.name,m.is_admin
            FROM organizations o
            JOIN memberships m ON m.organization_id=o.id
            WHERE m.user_id=$1
            AND ($2::uuid IS NULL OR o.id>$2)
            ORDER BY o.id
            LIMIT 50
            ",
        )
        .bind(self.user_id.into_uuid())
        .bind(after.map(OrganizationId::into_uuid))
        .fetch_all(&mut *self.tx)
        .await
        .map_err(storage)?;
        Ok(rows
            .into_iter()
            .map(|(id, name, is_admin)| OrganizationSummary {
                id: id.into(),
                name,
                is_admin,
            })
            .collect())
    }

    async fn commit(self: Box<Self>) -> Result<(), Error> {
        self.tx.commit().await.map_err(storage)
    }
}

#[async_trait]
impl OrganizationRepository for TenantWork {
    async fn authorize_change(
        mut self: Box<Self>,
        actor: &Actor,
    ) -> Result<Box<dyn OrganizationChange>, Error> {
        let organization = self.organization.into();
        self.precheck_admin_row(actor, organization).await?;
        // Take deletion-strength authority up front, before the actor/session
        // locks. Ordinary tenant work takes KEY SHARE before locking its actor.
        sqlx::query("SELECT id FROM organizations WHERE id=$1 FOR UPDATE")
            .bind(organization.into_uuid())
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(storage)?
            .ok_or(Error::Forbidden)?;
        if !self.locked_org_is_admin(actor, organization).await? {
            return Err(Error::Forbidden);
        }
        Ok(self)
    }
    async fn load_organization(&mut self) -> Result<String, Error> {
        sqlx::query_scalar("SELECT name FROM organizations WHERE id=$1")
            .bind(self.organization)
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(storage)?
            .ok_or(Error::Forbidden)
    }
    async fn list_members(&mut self, after: Option<UserId>) -> Result<Vec<MemberSummary>, Error> {
        let rows: Vec<(Uuid, bool)> = sqlx::query_as(
            r"
            SELECT user_id,is_admin
            FROM memberships
            WHERE organization_id=$1
            AND ($2::uuid IS NULL OR user_id>$2)
            ORDER BY user_id
            LIMIT 50
            ",
        )
        .bind(self.organization)
        .bind(after.map(UserId::into_uuid))
        .fetch_all(&mut *self.tx)
        .await
        .map_err(storage)?;
        Ok(rows
            .into_iter()
            .map(|(user_id, is_admin)| MemberSummary {
                user_id: user_id.into(),
                is_admin,
            })
            .collect())
    }
    async fn validate_actor(&mut self, actor: &Actor) -> Result<(), Error> {
        super::authority::lock_actor(&mut self.tx, actor).await?;
        super::authority::live_email(&mut self.tx, actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        Ok(())
    }
    async fn insert_organization(&mut self, id: OrganizationId, name: &str) -> Result<(), Error> {
        sqlx::query!(
            "INSERT INTO organizations(id,name) VALUES($1,$2)",
            id.into_uuid(),
            name
        )
        .execute(&mut *self.tx)
        .await
        .map_err(storage)?;
        Ok(())
    }
    async fn insert_admin(
        &mut self,
        organization: OrganizationId,
        user: UserId,
    ) -> Result<(), Error> {
        sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,true)")
            .bind(organization.into_uuid())
            .bind(user.into_uuid())
            .execute(&mut *self.tx)
            .await
            .map_err(storage)?;
        Ok(())
    }
}

#[async_trait]
impl OrganizationChange for TenantWork {
    async fn rename(&mut self, name: &str) -> Result<(), Error> {
        sqlx::query("UPDATE organizations SET name=$2, version=version+1 WHERE id=$1")
            .bind(self.organization)
            .bind(name)
            .execute(&mut *self.tx)
            .await
            .map_err(storage)?;
        Ok(())
    }

    async fn delete(&mut self) -> Result<(), Error> {
        sqlx::query("DELETE FROM organizations WHERE id=$1")
            .bind(self.organization)
            .execute(&mut *self.tx)
            .await
            .map_err(storage)?;
        Ok(())
    }
}
