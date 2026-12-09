#![allow(
    clippy::unwrap_used,
    reason = "Unexpected test results must fail immediately"
)]

use application::{
    Actor, Clock, IdGenerator,
    authentication::SecurityLimiter,
    authority::{OrganizationLockedAuthority, PrecheckedAuthority, UsersLockedAdminAuthority},
    invitations::{
        AuthorizedInvitationIssue, AuthorizedInvitationTransaction, InvitationTransaction,
        InvitationUnitOfWork, Invitations, ReceivedInvitation, UsersLockedInvitationAcceptance,
    },
    transaction::TenantTransaction,
};
use async_trait::async_trait;
use domain::{EmailAddress, Error, InvitationId, OrganizationId, ProjectId, UserId};
use jiff::{SignedDuration, Timestamp};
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
    Declined,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Record {
    organization_id: OrganizationId,
    invited_by: UserId,
    expires_at: Timestamp,
    email: String,
    is_admin: bool,
    token: Option<String>,
    status: RecordStatus,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
struct State {
    admins: BTreeSet<UserId>,
    emails: BTreeMap<UserId, String>,
    organizations: BTreeMap<OrganizationId, String>,
    invitations: BTreeMap<InvitationId, Record>,
    enqueued: Vec<(InvitationId, Uuid)>,
    members: BTreeMap<UserId, bool>,
    events: Vec<(String, Uuid)>,
    notifications: Vec<domain::Notification>,
    locks_acquired: usize,
    admit_error: Option<Error>,
}

#[derive(Clone, Default)]
struct Memory(Arc<Mutex<State>>);

struct EntryWork {
    organization: OrganizationId,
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

struct PendingAudit {
    memory: Memory,
    state: State,
}

#[async_trait]
impl InvitationUnitOfWork for Memory {
    async fn begin_invitations(
        &self,
        organization: OrganizationId,
    ) -> Result<Box<dyn InvitationTransaction>, Error> {
        Ok(Box::new(EntryWork {
            organization,
            memory: self.clone(),
            state: self.0.lock().unwrap().clone(),
        }))
    }

    async fn received_invitations(
        &self,
        actor: &Actor,
        after: Option<InvitationId>,
    ) -> Result<Vec<ReceivedInvitation>, Error> {
        let state = self.0.lock().unwrap();
        let email = state
            .emails
            .get(&actor.user_id)
            .ok_or(Error::Unauthenticated)?;
        Ok(state
            .invitations
            .iter()
            .filter(|(id, row)| {
                after.is_none_or(|cursor| **id > cursor)
                    && &row.email == email
                    && row.status == RecordStatus::Pending
                    && row.expires_at > FixedClock.now()
            })
            .take(50)
            .map(|(&id, row)| ReceivedInvitation {
                id,
                organization_id: row.organization_id,
                organization_name: state.organizations[&row.organization_id].clone(),
                is_admin: row.is_admin,
                expires_at: row.expires_at,
            })
            .collect())
    }

    async fn decline_invitation(
        &self,
        actor: &Actor,
        id: InvitationId,
    ) -> Result<Box<dyn TenantTransaction>, Error> {
        let mut state = self.0.lock().unwrap().clone();
        let email = state
            .emails
            .get(&actor.user_id)
            .ok_or(Error::Unauthenticated)?;
        let row = state
            .invitations
            .get_mut(&id)
            .filter(|row| {
                &row.email == email
                    && row.status == RecordStatus::Pending
                    && row.expires_at > FixedClock.now()
            })
            .ok_or(Error::NotFound)?;
        row.status = RecordStatus::Declined;
        row.token = None;
        Ok(Box::new(PendingAudit {
            memory: self.clone(),
            state,
        }))
    }
}

#[async_trait]
impl InvitationTransaction for EntryWork {
    async fn authorize_issuance<'a>(
        mut self: Box<Self>,
        actor: &Actor,
        recipient: &'a EmailAddress,
    ) -> Result<Box<dyn AuthorizedInvitationIssue + 'a>, Error> {
        if !self.state.admins.contains(&actor.user_id) {
            return Err(Error::Forbidden);
        }
        self.state.locks_acquired += 3;
        if let Some(error) = self.state.admit_error {
            return Err(error);
        }
        Ok(Box::new(LockedIssue {
            work: self,
            recipient,
        }))
    }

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

struct LockedIssue<'a> {
    work: Box<EntryWork>,
    recipient: &'a EmailAddress,
}

#[async_trait]
impl AuthorizedInvitationIssue for LockedIssue<'_> {
    async fn publish(
        self: Box<Self>,
        id: InvitationId,
        inviter: UserId,
        is_admin: bool,
        expires_at: Timestamp,
        correlation_id: Uuid,
    ) -> Result<Box<dyn TenantTransaction>, Error> {
        let LockedIssue {
            mut work,
            recipient,
        } = *self;
        let organization_id = work.organization;
        work.state.invitations.insert(
            id,
            Record {
                organization_id,
                invited_by: inviter,
                expires_at,
                email: recipient.as_str().into(),
                is_admin,
                token: None,
                status: RecordStatus::Pending,
            },
        );
        work.state.enqueued.push((id, correlation_id));
        Ok(Box::new(PendingAudit {
            state: work.state,
            memory: work.memory,
        }))
    }
}

#[async_trait]
impl AuthorizedInvitationTransaction for AuthorizedAdminWork {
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
    async fn notify(&mut self, notification: &domain::Notification) -> Result<(), Error> {
        self.state.notifications.push(notification.clone());
        Ok(())
    }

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
    ) -> Result<
        (
            Box<dyn TenantTransaction>,
            application::invitations::AcceptedInvitation,
        ),
        Error,
    > {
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
        let accepted = application::invitations::AcceptedInvitation {
            invited_by: record.invited_by,
            invitee_email: record.email.clone(),
            is_admin: record.is_admin,
        };
        self.state
            .members
            .entry(actor.user_id)
            .or_insert(record.is_admin);
        Ok((
            Box::new(PendingAudit {
                memory: self.memory,
                state: self.state,
            }),
            accepted,
        ))
    }
}

#[async_trait]
impl TenantTransaction for PendingAudit {
    async fn notify(&mut self, notification: &domain::Notification) -> Result<(), Error> {
        self.state.notifications.push(notification.clone());
        Ok(())
    }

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
    fn notification(&self) -> domain::NotificationId {
        Uuid::now_v7().into()
    }
}

struct FixedClock;
impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_second(1_700_000_000).unwrap() + SignedDuration::from_secs(1)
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
#[expect(
    clippy::too_many_lines,
    reason = "One ordered invitation journey retains shared state across lifecycle assertions"
)]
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
    assert_eq!(final_state.notifications.len(), 1);
    assert_eq!(
        final_state.notifications[0].audience,
        domain::NotificationAudience::User(admin.user_id)
    );
    assert_eq!(
        final_state.notifications[0].payload,
        domain::NotificationPayload::InvitationAccepted {
            invitee_email: "invitee@example.test".into(),
            is_admin: true,
        }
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

struct RecordingLimiter {
    keys: Mutex<Vec<String>>,
    result: Mutex<Result<(), Error>>,
}
impl RecordingLimiter {
    fn new(result: Result<(), Error>) -> Self {
        Self {
            keys: Mutex::new(Vec::new()),
            result: Mutex::new(result),
        }
    }
}
#[async_trait]
impl SecurityLimiter for RecordingLimiter {
    async fn admit(&self, key: &str) -> Result<(), Error> {
        self.keys.lock().unwrap().push(key.into());
        *self.result.lock().unwrap()
    }
}

#[tokio::test]
async fn invitation_rate_limits_run_after_authorization_and_publish_nothing_on_rejection() {
    let memory = Memory::default();
    let admin = actor();
    let outsider = actor();
    let org: OrganizationId = Uuid::now_v7().into();
    memory.0.lock().unwrap().admins.insert(admin.user_id);

    let limiter = Arc::new(RecordingLimiter::new(Err(Error::RateLimited)));
    let service = Invitations::new(
        Arc::new(memory.clone()),
        Arc::new(SequenceIds(Mutex::new(100))),
        Arc::new(FixedClock),
    )
    .with_limiter(limiter.clone());

    // Non-admins fail authorization before touching the supplemental limiter.
    assert_eq!(
        service
            .invite(&outsider, org, "victim@example.test", false)
            .await,
        Err(Error::Forbidden)
    );
    assert!(limiter.keys.lock().unwrap().is_empty());

    // Supplemental limiter rejection aborts before inserting, enqueuing, or auditing.
    assert_eq!(
        service
            .invite(&admin, org, "  VICTIM@EXAMPLE.TEST ", false)
            .await,
        Err(Error::RateLimited)
    );
    assert_eq!(
        limiter.keys.lock().unwrap().as_slice(),
        ["invite:victim@example.test"]
    );
    {
        let state = memory.0.lock().unwrap();
        assert!(state.invitations.is_empty());
        assert_eq!(state.enqueued, []);
        assert_eq!(state.events, []);
    }

    // An exhausted organization never charges the supplemental recipient bucket.
    *limiter.result.lock().unwrap() = Ok(());
    memory.0.lock().unwrap().admit_error = Some(Error::RateLimited);
    assert_eq!(
        service
            .invite(&admin, org, "victim@example.test", false)
            .await,
        Err(Error::RateLimited)
    );
    assert_eq!(limiter.keys.lock().unwrap().len(), 1);
    let state = memory.0.lock().unwrap();
    assert!(state.invitations.is_empty());
    assert_eq!(state.enqueued, []);
    assert_eq!(state.events, []);
}

#[tokio::test]
async fn decline_publishes_one_recipient_event_and_no_membership() {
    let memory = Memory::default();
    let (admin, invitee, outsider) = (actor(), actor(), actor());
    let org = OrganizationId::from(Uuid::now_v7());
    {
        let mut state = memory.0.lock().unwrap();
        state.organizations.insert(org, "Example".into());
        state.admins.insert(admin.user_id);
        state
            .emails
            .insert(invitee.user_id, "invited@example.test".into());
        state
            .emails
            .insert(outsider.user_id, "other@example.test".into());
    }
    let service = Invitations::new(
        Arc::new(memory.clone()),
        Arc::new(SequenceIds(Mutex::new(0))),
        Arc::new(FixedClock),
    );
    let id = service
        .invite(&admin, org, "invited@example.test", true)
        .await
        .unwrap();
    assert_eq!(
        service.received_invitations(&invitee, None).await.unwrap(),
        [ReceivedInvitation {
            id,
            organization_id: org,
            organization_name: "Example".into(),
            is_admin: true,
            expires_at: FixedClock.now() + SignedDuration::from_hours(24),
        }]
    );
    assert_eq!(
        service.received_invitations(&outsider, None).await.unwrap(),
        []
    );
    assert_eq!(
        service.decline_invitation(&outsider, id).await,
        Err(Error::NotFound)
    );
    service.decline_invitation(&invitee, id).await.unwrap();
    assert_eq!(
        service.decline_invitation(&invitee, id).await,
        Err(Error::NotFound)
    );
    assert_eq!(
        service.received_invitations(&invitee, None).await.unwrap(),
        []
    );
    let state = memory.0.lock().unwrap();
    assert!(state.members.is_empty());
    assert_eq!(
        state.events,
        [
            ("invitation.created".into(), id.into_uuid()),
            ("invitation.declined".into(), id.into_uuid())
        ]
    );
}
