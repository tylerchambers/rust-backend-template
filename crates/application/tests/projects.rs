#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

use application::{
    Actor, IdGenerator, Projects,
    authority::TenantAuthority,
    projects::*,
    transaction::{NotificationPublisher, TenantTransaction},
};
use async_trait::async_trait;
use domain::{Error, InvitationId, OrganizationId, Project, ProjectId, UserId};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use uuid::Uuid;
#[path = "support/project_contract.rs"]
mod contract;

#[derive(Clone, Default)]
struct State {
    sessions: BTreeMap<Uuid, UserId>,
    projects: BTreeMap<Uuid, Project>,
    index: BTreeMap<Uuid, Project>,
    jobs: Vec<ProjectId>,
    audits: Vec<String>,
    notifications: Vec<domain::Notification>,
    list_reads: usize,
}
fn state_with_sessions(actors: &[&Actor]) -> Arc<Mutex<State>> {
    Arc::new(Mutex::new(State {
        sessions: actors
            .iter()
            .map(|a| (a.session_id.into_uuid(), a.user_id))
            .collect(),
        ..State::default()
    }))
}
struct Memory {
    state: Arc<Mutex<State>>,
    member: UserId,
    org: OrganizationId,
    fail_audit: bool,
}
struct Work {
    state: State,
    published: Arc<Mutex<State>>,
    member: UserId,
    org: OrganizationId,
    requested: OrganizationId,
    fail_audit: bool,
}
struct TestClock;
impl application::Clock for TestClock {
    fn now(&self) -> jiff::Timestamp {
        jiff::Timestamp::from_second(0).unwrap()
    }
}
struct Ids;
impl IdGenerator for Ids {
    fn organization(&self) -> OrganizationId {
        Uuid::now_v7().into()
    }
    fn project(&self) -> ProjectId {
        Uuid::now_v7().into()
    }
    fn invitation(&self) -> InvitationId {
        Uuid::now_v7().into()
    }
    fn notification(&self) -> domain::NotificationId {
        Uuid::now_v7().into()
    }
}
#[async_trait]
impl ProjectUnitOfWork for Memory {
    async fn begin_projects(
        &self,
        requested: OrganizationId,
    ) -> Result<Box<dyn ProjectTransaction>, Error> {
        Ok(Box::new(Work {
            state: self.state.lock().unwrap().clone(),
            published: self.state.clone(),
            member: self.member,
            org: self.org,
            requested,
            fail_audit: self.fail_audit,
        }))
    }
}
#[async_trait]
impl TenantAuthority for Work {
    async fn admin_status(&mut self, actor: &Actor, org: OrganizationId) -> Result<bool, Error> {
        if self.state.sessions.get(&actor.session_id.into_uuid()) != Some(&actor.user_id) {
            return Err(Error::Unauthenticated);
        }
        if actor.user_id == self.member && org == self.org && org == self.requested {
            Ok(false)
        } else {
            Err(Error::Forbidden)
        }
    }
}
#[async_trait]
impl ProjectRepository for Work {
    async fn enqueue_project_change(&mut self, id: ProjectId, _: Uuid) -> Result<(), Error> {
        let current = self.load_project(id).await?;
        self.state.index.insert(id.into_uuid(), current);
        self.state.jobs.push(id);
        Ok(())
    }

    async fn insert_project(&mut self, p: &Project) -> Result<(), Error> {
        self.state.projects.insert(p.id.into_uuid(), p.clone());
        Ok(())
    }
    async fn load_project(&mut self, id: ProjectId) -> Result<Project, Error> {
        self.state
            .projects
            .get(&id.into_uuid())
            .filter(|p| p.organization_id == self.requested)
            .cloned()
            .ok_or(Error::NotFound)
    }
    async fn save_project(&mut self, p: &Project, expected: i64) -> Result<(), Error> {
        let stored = self.load_project(p.id).await?;
        if stored.version != expected || (stored.archived && p.name != stored.name) {
            return Err(Error::Conflict);
        }
        self.state.projects.insert(p.id.into_uuid(), p.clone());
        Ok(())
    }
    async fn search_projects(
        &mut self,
        term: &str,
        after: Option<ProjectId>,
        archived: bool,
    ) -> Result<Vec<Project>, Error> {
        let term = term.to_lowercase();
        Ok(self
            .state
            .index
            .values()
            .filter(|p| {
                p.organization_id == self.requested
                    && p.archived == archived
                    && after.is_none_or(|a| p.id.into_uuid() > a.into_uuid())
                    && p.name.to_lowercase().contains(&term)
            })
            .take(50)
            .cloned()
            .collect())
    }
    async fn list_projects(
        &mut self,
        after: Option<ProjectId>,
        archived: bool,
    ) -> Result<Vec<Project>, Error> {
        self.state.list_reads += 1;
        Ok(self
            .state
            .projects
            .values()
            .filter(|p| {
                p.organization_id == self.requested
                    && p.archived == archived
                    && after.is_none_or(|a| p.id.into_uuid() > a.into_uuid())
            })
            .take(50)
            .cloned()
            .collect())
    }
}
#[async_trait]
impl ProjectTransaction for Work {
    async fn commit_change(mut self: Box<Self>, actor: &Actor) -> Result<(), Error> {
        let org = self.requested;
        self.require_member(actor, org).await?;
        self.commit().await
    }
}
#[async_trait]
impl NotificationPublisher for Work {
    async fn notify(&mut self, notification: &domain::Notification) -> Result<(), Error> {
        self.state.notifications.push(notification.clone());
        Ok(())
    }
}

#[async_trait]
impl TenantTransaction for Work {
    async fn audit(&mut self, _: &Actor, action: &str, _: Uuid) -> Result<(), Error> {
        if self.fail_audit {
            return Err(Error::Unavailable);
        }
        self.state.audits.push(action.into());
        Ok(())
    }
    async fn commit(self: Box<Self>) -> Result<(), Error> {
        *self.published.lock().unwrap() = self.state;
        Ok(())
    }
}
fn actor() -> Actor {
    Actor {
        user_id: Uuid::now_v7().into(),
        session_id: Uuid::now_v7().into(),
        email_verified_at: jiff::Timestamp::UNIX_EPOCH,
        correlation_id: Uuid::now_v7(),
    }
}
#[tokio::test]
async fn memory_obeys_shared_project_contract() {
    let member = actor();
    let stranger = actor();
    let org = Uuid::now_v7().into();
    let memory = Arc::new(Memory {
        state: state_with_sessions(&[&member, &stranger]),
        member: member.user_id,
        org,
        fail_audit: false,
    });
    contract::project_contract(
        &Projects::new(memory.clone(), Arc::new(Ids), Arc::new(TestClock)),
        &member,
        &stranger,
        org,
    )
    .await;
    let state = memory.state.lock().unwrap();
    assert_eq!(state.jobs.len(), 4);
    assert_eq!(state.notifications.len(), 1);
    assert_eq!(
        state.notifications[0].subject_id,
        state.projects.values().next().unwrap().id.into_uuid()
    );
    assert_eq!(
        state.notifications[0].audience,
        domain::NotificationAudience::Organization
    );
    assert_eq!(
        state.audits,
        [
            "project.created",
            "project.updated",
            "project.archived",
            "project.unarchived"
        ]
    );
}
#[tokio::test]
async fn audit_failure_publishes_neither_project_nor_job() {
    let member = actor();
    let org = Uuid::now_v7().into();
    let memory = Arc::new(Memory {
        state: state_with_sessions(&[&member]),
        member: member.user_id,
        org,
        fail_audit: true,
    });
    let service = Projects::new(memory.clone(), Arc::new(Ids), Arc::new(TestClock));
    assert!(matches!(
        service.create(&member, org, "Rollback".into()).await,
        Err(Error::Unavailable)
    ));
    let state = memory.state.lock().unwrap();
    assert!(state.projects.is_empty());
    assert_eq!(state.notifications, [] as [domain::Notification; 0]);
    assert_eq!(state.jobs, [] as [domain::ProjectId; 0]);
    assert_eq!(state.audits, [] as [std::string::String; 0]);
}

#[derive(Default)]
struct EmptyPage(AtomicUsize);

#[async_trait]
impl ProjectCache for EmptyPage {
    async fn get(&self, _: OrganizationId) -> Result<Option<Vec<Project>>, Error> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(Some(Vec::new()))
    }
    async fn put(&self, _: OrganizationId, _: &[Project]) -> Result<(), Error> {
        panic!("only a first-page miss should fill the cache")
    }
    async fn invalidate(&self, _: OrganizationId) -> Result<(), Error> {
        panic!("reads must not invalidate the cache")
    }
}

#[tokio::test]
async fn authorized_first_page_hits_skip_storage_and_other_reads_bypass_the_cache() {
    let member = actor();
    let stranger = actor();
    let org = Uuid::now_v7().into();
    let memory = Arc::new(Memory {
        state: state_with_sessions(&[&member, &stranger]),
        member: member.user_id,
        org,
        fail_audit: false,
    });
    let service = Projects::new(memory.clone(), Arc::new(Ids), Arc::new(TestClock));
    let project = service
        .create(&member, org, "Indexed".into())
        .await
        .unwrap();
    let cache = Arc::new(EmptyPage::default());
    let service = service.with_cache(cache.clone());
    assert!(
        service
            .list(&member, org, None, false)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(memory.state.lock().unwrap().list_reads, 0);
    assert!(matches!(
        service.list(&stranger, org, None, false).await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        service.list(&actor(), org, None, false).await,
        Err(Error::Unauthenticated)
    ));
    let next = service
        .list(&member, org, Some(Uuid::nil().into()), false)
        .await
        .unwrap();
    assert_eq!(next[0].id, project.id);
    assert_eq!(memory.state.lock().unwrap().list_reads, 1);
    let found = service
        .search(&member, org, "nD", None, false)
        .await
        .unwrap();
    assert_eq!(found[0].id, project.id);
    assert!(
        service
            .list(&member, org, None, true)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(memory.state.lock().unwrap().list_reads, 2);
    assert_eq!(cache.0.load(Ordering::Relaxed), 1);
}
