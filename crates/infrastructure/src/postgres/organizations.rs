use super::transaction::{AuthorizedDiscoveryWork, DiscoveryWork, TenantWork, set_discovery_user};
use application::Actor;
use application::memberships::MembershipRepository;
use application::organizations::{
    AuthorizedDiscoveryTransaction, DiscoveryTransaction, MemberSummary, OrganizationChange,
    OrganizationDetail, OrganizationRepository, OrganizationSummary,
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
        set_discovery_user(&mut self.tx, Some(actor.user_id.into_uuid()))
            .await
            .map_err(storage)?;
        Ok(Box::new(AuthorizedDiscoveryWork {
            tx: self.tx,
            actor: actor.clone(),
        }))
    }
}

#[async_trait]
impl AuthorizedDiscoveryTransaction for AuthorizedDiscoveryWork {
    async fn list_organizations(
        &mut self,
        after: Option<OrganizationId>,
        archived: bool,
    ) -> Result<Vec<OrganizationSummary>, Error> {
        let rows: Vec<(Uuid, String, bool, bool)> = sqlx::query_as(
            r"
            SELECT o.id,o.name,m.is_admin, (public.work_access_until($1,$4,o.id)>clock_timestamp()) IS NOT TRUE
            FROM organizations o
            JOIN memberships m ON m.organization_id=o.id
            WHERE m.user_id=$1
            AND EXISTS (SELECT FROM sessions s WHERE s.id=$4 AND (s.work_organization_id IS NULL OR s.work_organization_id=o.id))
            AND o.archived=$3
            AND ($2::uuid IS NULL OR o.id>$2)
            ORDER BY o.id
            LIMIT 50
            ",
        )
        .bind(self.actor.user_id.into_uuid())
        .bind(after.map(OrganizationId::into_uuid))
        .bind(archived)
        .bind(self.actor.session_id.into_uuid())
        .fetch_all(&mut *self.tx)
        .await
        .map_err(storage)?;
        Ok(rows
            .into_iter()
            .map(
                |(id, name, is_admin, work_sso_required)| OrganizationSummary {
                    work_sso_required,
                    id: id.into(),
                    name,
                    is_admin: is_admin && !work_sso_required,
                },
            )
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
        // Serialize changes against ordinary tenant work before locking the actor.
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
    async fn load_organization(
        &mut self,
        user: UserId,
        is_admin: bool,
    ) -> Result<OrganizationDetail, Error> {
        let name = sqlx::query_scalar("SELECT name FROM organizations WHERE id=$1")
            .bind(self.organization)
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(storage)?
            .ok_or(Error::Forbidden)?;
        Ok(OrganizationDetail {
            id: self.organization.into(),
            name,
            is_admin,
            can_leave: !is_admin || self.has_other_active_admin(user).await?,
        })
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
    async fn require_account_session(&mut self, actor: &Actor) -> Result<(), Error> {
        super::authority::lock_actor(&mut self.tx, actor).await?;
        super::authority::live_email(&mut self.tx, actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        super::authority::require_account_scope(
            &mut self.tx,
            actor.user_id.into_uuid(),
            actor.session_id.into_uuid(),
        )
        .await?;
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
        sqlx::query("UPDATE organizations SET name=$2, version=version+1 WHERE id=$1 AND NOT archived RETURNING id")
            .bind(self.organization)
            .bind(name)
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(storage)?
            .ok_or(Error::Forbidden)?;
        Ok(())
    }

    async fn set_archived(&mut self, archived: bool, correlation_id: Uuid) -> Result<(), Error> {
        sqlx::query("UPDATE organizations SET archived=$2, version=version+1 WHERE id=$1 AND archived<>$2 RETURNING id")
            .bind(self.organization)
            .bind(archived)
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(storage)?
            .ok_or(Error::Conflict)?;
        if !archived {
            self.resume_invitation_delivery(correlation_id).await?;
        }
        Ok(())
    }
}
