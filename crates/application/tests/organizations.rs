#![allow(
    clippy::unwrap_used,
    reason = "Test setup and assertions fail immediately on unexpected errors"
)]

use application::{
    Actor, IdGenerator, Organizations,
    organizations::{
        AuthorizedDiscoveryTransaction, DiscoveryTransaction, OrganizationSummary,
        OrganizationTransaction, OrganizationUnitOfWork,
    },
};
use async_trait::async_trait;
use domain::{Error, InvitationId, OrganizationId, ProjectId};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

struct Discovery {
    live: bool,
    committed: Arc<Mutex<bool>>,
}

struct DiscoveryWork {
    live: bool,
    committed: Arc<Mutex<bool>>,
}

struct AuthorizedDiscoveryWork {
    committed: Arc<Mutex<bool>>,
}

#[async_trait]
impl OrganizationUnitOfWork for Discovery {
    async fn begin_discovery(&self) -> Result<Box<dyn DiscoveryTransaction>, Error> {
        Ok(Box::new(DiscoveryWork {
            live: self.live,
            committed: self.committed.clone(),
        }))
    }

    async fn begin_organization(
        &self,
        _: OrganizationId,
    ) -> Result<Box<dyn OrganizationTransaction>, Error> {
        // Discovery must never select a tenant, even a nil sentinel.
        Err(Error::Forbidden)
    }
}

#[async_trait]
impl DiscoveryTransaction for DiscoveryWork {
    async fn authorize_discovery(
        self: Box<Self>,
        _: &Actor,
    ) -> Result<Box<dyn AuthorizedDiscoveryTransaction>, Error> {
        if !self.live {
            return Err(Error::Unauthenticated);
        }
        Ok(Box::new(AuthorizedDiscoveryWork {
            committed: self.committed,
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
        let id = Uuid::from_u128(2).into();
        Ok(if !archived && after.is_none_or(|cursor| cursor < id) {
            vec![OrganizationSummary {
                id,
                name: "Discovered".into(),
                is_admin: false,
            }]
        } else {
            vec![]
        })
    }

    async fn commit(self: Box<Self>) -> Result<(), Error> {
        *self.committed.lock().unwrap() = true;
        Ok(())
    }
}

struct UnusedIds;
impl IdGenerator for UnusedIds {
    fn organization(&self) -> OrganizationId {
        Uuid::nil().into()
    }
    fn project(&self) -> ProjectId {
        Uuid::nil().into()
    }
    fn invitation(&self) -> InvitationId {
        Uuid::nil().into()
    }
    fn notification(&self) -> domain::NotificationId {
        Uuid::nil().into()
    }
}

fn actor() -> Actor {
    Actor {
        correlation_id: Uuid::now_v7(),
        user_id: Uuid::now_v7().into(),
        session_id: Uuid::now_v7().into(),
        email_verified_at: jiff::Timestamp::UNIX_EPOCH,
    }
}

#[tokio::test]
async fn discovery_uses_account_scope_and_preserves_exclusive_cursor() {
    let committed = Arc::new(Mutex::new(false));
    let service = Organizations::new(
        Arc::new(Discovery {
            live: true,
            committed: committed.clone(),
        }),
        Arc::new(UnusedIds),
    );
    let actor = actor();
    let rows = service.list(&actor, None, false).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, Uuid::from_u128(2).into());
    assert_eq!(rows[0].name, "Discovered");
    assert!(!rows[0].is_admin);
    assert!(*committed.lock().unwrap());
    assert!(
        service
            .list(&actor, Some(rows[0].id), false)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn discovery_rejects_stale_actor_without_committing() {
    let committed = Arc::new(Mutex::new(false));
    let service = Organizations::new(
        Arc::new(Discovery {
            live: false,
            committed: committed.clone(),
        }),
        Arc::new(UnusedIds),
    );
    assert!(matches!(
        service.list(&actor(), None, false).await,
        Err(Error::Unauthenticated)
    ));
    assert!(!*committed.lock().unwrap());
}
