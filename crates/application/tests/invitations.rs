#![allow(
    clippy::unwrap_used,
    reason = "Unexpected test results must fail immediately"
)]

use application::{
    Actor, Clock, IdGenerator,
    authority::{OrganizationLockedAuthority, PrecheckedAuthority, UsersLockedAdminAuthority},
    invitations::{
        AuthorizedInvitationTransaction, InvitationRepository, InvitationTransaction,
        InvitationUnitOfWork, Invitations, UsersLockedInvitationAcceptance,
    },
    transaction::TenantTransaction,
};
use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use domain::{Error, InvitationId, OrganizationId, ProjectId, UserId};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
enum RecordStatus {
    Pending,
    Accepted,
    Revoked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Record {
    email: String,
    is_admin: bool,
    token: Option<String>,
    status: RecordStatus,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
struct State {
    admins: BTreeSet<UserId>,
    emails: BTreeMap<UserId, String>,
    invitations: BTreeMap<InvitationId, Record>,
    enqueued: Vec<(InvitationId, Uuid)>,
    members: BTreeMap<UserId, bool>,
    events: Vec<(String, Uuid)>,
    locks_acquired: usize,
}

#[derive(Clone, Default)]
struct Memory(Arc<Mutex<State>>);

struct EntryWork {
    memory: Memory,
    state: State,
}

struct PrecheckedAdminWork {
    memory: Memory,
    state: State,
}

struct OrgLockedAdminWork {
    memory: Memory,
    state: State,
}

struct UsersLockedAdminWork {
    memory: Memory,
    state: State,
    users: Vec<UserId>,
}

struct AuthorizedAdminWork {
    memory: Memory,
    state: State,
}

struct PrecheckedAcceptWork {
    memory: Memory,
    state: State,
}

struct OrgLockedAcceptWork {
    memory: Memory,
    state: State,
}

struct UsersLockedAcceptWork {
    memory: Memory,
    state: State,
    users: Vec<UserId>,
}

struct AcceptedWork {
    memory: Memory,
    state: State,
}

#[async_trait]
impl InvitationUnitOfWork for Memory {
    async fn begin_invitations(
        &self,
        _: OrganizationId,
    ) -> Result<Box<dyn InvitationTransaction>, Error> {
        Ok(Box::new(EntryWork {
            memory: self.clone(),
            state: self.0.lock().unwrap().clone(),
        }))
    }
}

#[async_trait]
impl InvitationTransaction for EntryWork {
    async fn precheck_admin(
        self: Box<Self>,
        actor: &Actor,
        _: OrganizationId,
    ) -> Result<
        Box<
            dyn PrecheckedAuthority<
                dyn UsersLockedAdminAuthority<dyn AuthorizedInvitationTransaction>,
            >,
        >,
        Error,
    > {
        if !self.state.admins.contains(&actor.user_id) {
            return Err(Error::Forbidden);
        }
        Ok(Box::new(PrecheckedAdminWork {
            memory: self.memory,
            state: self.state,
        }))
    }

    async fn precheck_invitation(
        self: Box<Self>,
        actor: &Actor,
        id: InvitationId,
        token: &str,
    ) -> Result<Box<dyn PrecheckedAuthority<dyn UsersLockedInvitationAcceptance>>, Error> {
        let email = self
            .state
            .emails
            .get(&actor.user_id)
            .ok_or(Error::Unauthenticated)?;
        let matching = self.state.invitations.get(&id).is_some_and(|record| {
            record.status == RecordStatus::Pending
                && record.email == *email
                && record.token.as_deref() == Some(token)
        });
        if !matching {
            return Err(Error::Forbidden);
        }
        Ok(Box::new(PrecheckedAcceptWork {
            memory: self.memory,
            state: self.state,
        }))
    }
}

#[async_trait]
impl PrecheckedAuthority<dyn UsersLockedAdminAuthority<dyn AuthorizedInvitationTransaction>>
    for PrecheckedAdminWork
{
    async fn lock_organization(
        mut self: Box<Self>,
    ) -> Result<
        Box<
            dyn OrganizationLockedAuthority<
                dyn UsersLockedAdminAuthority<dyn AuthorizedInvitationTransaction>,
            >,
        >,
        Error,
    > {
        self.state.locks_acquired += 1;
        Ok(Box::new(OrgLockedAdminWork {
            memory: self.memory,
            state: self.state,
        }))
    }
}

#[async_trait]
impl OrganizationLockedAuthority<dyn UsersLockedAdminAuthority<dyn AuthorizedInvitationTransaction>>
    for OrgLockedAdminWork
{
    async fn lock_users(
        mut self: Box<Self>,
        users: &[UserId],
    ) -> Result<Box<dyn UsersLockedAdminAuthority<dyn AuthorizedInvitationTransaction>>, Error>
    {
        self.state.locks_acquired += 1;
        Ok(Box::new(UsersLockedAdminWork {
            memory: self.memory,
            state: self.state,
            users: users.to_vec(),
        }))
    }
}

#[async_trait]
impl UsersLockedAdminAuthority<dyn AuthorizedInvitationTransaction> for UsersLockedAdminWork {
    async fn authorize_admin(
        self: Box<Self>,
        actor: &Actor,
        _: OrganizationId,
    ) -> Result<Box<dyn AuthorizedInvitationTransaction>, Error> {
        assert!(self.users.contains(&actor.user_id));
        if !self.state.admins.contains(&actor.user_id) {
            return Err(Error::Forbidden);
        }
        Ok(Box::new(AuthorizedAdminWork {
            memory: self.memory,
            state: self.state,
        }))
    }
}

#[async_trait]
impl InvitationRepository for AuthorizedAdminWork {
    async fn insert_invitation(
        &mut self,
        id: InvitationId,
        email: &str,
        is_admin: bool,
        _: DateTime<Utc>,
    ) -> Result<(), Error> {
        self.state.invitations.insert(
            id,
            Record {
                email: email.into(),
                is_admin,
                token: None,
                status: RecordStatus::Pending,
            },
        );
        Ok(())
    }

    async fn enqueue_invitation(
        &mut self,
        id: InvitationId,
        correlation_id: Uuid,
    ) -> Result<(), Error> {
        self.state.enqueued.push((id, correlation_id));
        Ok(())
    }

    async fn revoke_invitation(&mut self, id: InvitationId) -> Result<(), Error> {
        let record = self.state.invitations.get_mut(&id).ok_or(Error::NotFound)?;
        if record.status != RecordStatus::Pending {
            return Err(Error::NotFound);
        }
        record.status = RecordStatus::Revoked;
        Ok(())
    }
}

#[async_trait]
impl TenantTransaction for AuthorizedAdminWork {
    async fn audit(&mut self, _: &Actor, action: &str, subject: Uuid) -> Result<(), Error> {
        self.state.events.push((action.into(), subject));
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), Error> {
        *self.memory.0.lock().unwrap() = self.state;
        Ok(())
    }
}

#[async_trait]
impl PrecheckedAuthority<dyn UsersLockedInvitationAcceptance> for PrecheckedAcceptWork {
    async fn lock_organization(
        mut self: Box<Self>,
    ) -> Result<Box<dyn OrganizationLockedAuthority<dyn UsersLockedInvitationAcceptance>>, Error>
    {
        self.state.locks_acquired += 1;
        Ok(Box::new(OrgLockedAcceptWork {
            memory: self.memory,
            state: self.state,
        }))
    }
}

#[async_trait]
impl OrganizationLockedAuthority<dyn UsersLockedInvitationAcceptance> for OrgLockedAcceptWork {
    async fn lock_users(
        mut self: Box<Self>,
        users: &[UserId],
    ) -> Result<Box<dyn UsersLockedInvitationAcceptance>, Error> {
        self.state.locks_acquired += 1;
        Ok(Box::new(UsersLockedAcceptWork {
            memory: self.memory,
            state: self.state,
            users: users.to_vec(),
        }))
    }
}

#[async_trait]
impl UsersLockedInvitationAcceptance for UsersLockedAcceptWork {
    async fn accept_invitation(
        mut self: Box<Self>,
        actor: &Actor,
        id: InvitationId,
        token: &str,
    ) -> Result<Box<dyn TenantTransaction>, Error> {
        assert!(self.users.contains(&actor.user_id));
        let email = self
            .state
            .emails
            .get(&actor.user_id)
            .ok_or(Error::Unauthenticated)?
            .clone();
        let record = self
            .state
            .invitations
            .get_mut(&id)
            .ok_or(Error::Forbidden)?;
        if record.status != RecordStatus::Pending
            || record.email != email
            || record.token.as_deref() != Some(token)
        {
            return Err(Error::Forbidden);
        }
        record.status = RecordStatus::Accepted;
        self.state
            .members
            .entry(actor.user_id)
            .or_insert(record.is_admin);
        Ok(Box::new(AcceptedWork {
            memory: self.memory,
            state: self.state,
        }))
    }
}

#[async_trait]
impl TenantTransaction for AcceptedWork {
    async fn audit(&mut self, _: &Actor, action: &str, subject: Uuid) -> Result<(), Error> {
        self.state.events.push((action.into(), subject));
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), Error> {
        *self.memory.0.lock().unwrap() = self.state;
        Ok(())
    }
}

struct SequenceIds(Mutex<u128>);
impl IdGenerator for SequenceIds {
    fn organization(&self) -> OrganizationId {
        Uuid::from_u128(1).into()
    }
    fn project(&self) -> ProjectId {
        Uuid::from_u128(1).into()
    }
    fn invitation(&self) -> InvitationId {
        let mut next = self.0.lock().unwrap();
        *next += 1;
        Uuid::from_u128(*next).into()
    }
}

struct FixedClock;
impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000, 0).unwrap() + Duration::seconds(1)
    }
}

fn actor() -> Actor {
    Actor {
        correlation_id: Uuid::now_v7(),
        user_id: Uuid::now_v7().into(),
        session_id: Uuid::now_v7().into(),
    }
}

#[tokio::test]
async fn invitation_workflows_enforce_precheck_locking_and_terminal_transitions() {
    let memory = Memory::default();
    let admin = actor();
    let invitee = actor();
    let outsider = actor();
    let org: OrganizationId = Uuid::now_v7().into();

    {
        let mut state = memory.0.lock().unwrap();
        state.admins.insert(admin.user_id);
        state
            .emails
            .insert(invitee.user_id, "invitee@example.test".into());
        state
            .emails
            .insert(outsider.user_id, "outsider@example.test".into());
    }

    let service = Invitations::new(
        Arc::new(memory.clone()),
        Arc::new(SequenceIds(Mutex::new(10))),
        Arc::new(FixedClock),
    );

    // Non-admin fails pre-check without acquiring any locks.
    assert_eq!(
        service
            .invite(&outsider, org, "invitee@example.test", false)
            .await,
        Err(Error::Forbidden)
    );
    assert_eq!(memory.0.lock().unwrap().locks_acquired, 0);

    // Admin creates an undelivered invitation, enqueues delivery, and audits.
    let accepted_id = service
        .invite(&admin, org, "  INVITEE@EXAMPLE.TEST ", true)
        .await
        .unwrap();
    // Acceptance fails before delivery (no token yet).
    assert_eq!(
        service
            .accept(&invitee, org, accepted_id, "delivered-token")
            .await,
        Err(Error::Forbidden)
    );

    // Simulate delivery populating the token, then accept.
    memory
        .0
        .lock()
        .unwrap()
        .invitations
        .get_mut(&accepted_id)
        .unwrap()
        .token = Some("delivered-token".into());
    service
        .accept(&invitee, org, accepted_id, "delivered-token")
        .await
        .unwrap();

    // Terminal accepted invitation cannot be accepted again or revoked.
    assert_eq!(
        service
            .accept(&invitee, org, accepted_id, "delivered-token")
            .await,
        Err(Error::Forbidden)
    );
    assert_eq!(
        service.revoke_invitation(&admin, org, accepted_id).await,
        Err(Error::NotFound)
    );

    // Second invitation can be revoked while pending, and becomes terminal.
    let revoked_id = service
        .invite(&admin, org, "outsider@example.test", false)
        .await
        .unwrap();
    service
        .revoke_invitation(&admin, org, revoked_id)
        .await
        .unwrap();
    assert_eq!(
        service.revoke_invitation(&admin, org, revoked_id).await,
        Err(Error::NotFound)
    );

    let final_state = memory.0.lock().unwrap();
    assert_eq!(final_state.members.get(&invitee.user_id), Some(&true));
    assert_eq!(
        final_state.invitations[&accepted_id].status,
        RecordStatus::Accepted
    );
    assert_eq!(
        final_state.invitations[&revoked_id].status,
        RecordStatus::Revoked
    );
    assert_eq!(
        final_state.events,
        [
            ("invitation.created".into(), accepted_id.into_uuid()),
            ("invitation.accepted".into(), accepted_id.into_uuid()),
            ("invitation.created".into(), revoked_id.into_uuid()),
            ("invitation.revoked".into(), revoked_id.into_uuid()),
        ]
    );
}
