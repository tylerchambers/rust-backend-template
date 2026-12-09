#![allow(
    clippy::unwrap_used,
    reason = "Unexpected test results must fail immediately"
)]

use application::{
    Actor,
    authority::{OrganizationLockedAuthority, PrecheckedAuthority, UsersLockedAdminAuthority},
    memberships::{
        AuthorizedMembershipTransaction, MembershipRepository, MembershipTransaction,
        MembershipUnitOfWork, Memberships, OwnMembership,
    },
    transaction::TenantTransaction,
};
use async_trait::async_trait;
use domain::{Error, InvitationId, OrganizationId, UserId};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};
use uuid::Uuid;

#[derive(Clone, Default, Debug, PartialEq)]
struct State {
    members: BTreeMap<UserId, bool>,
    disabled: BTreeSet<UserId>,
    pending_invitations: BTreeMap<UserId, Vec<InvitationId>>,
    retired: Vec<UserId>,
    events: Vec<(String, Uuid)>,
}

#[derive(Clone, Default)]
struct Memory(Arc<Mutex<State>>);

struct UncheckedWork {
    memory: Memory,
    state: State,
}

struct PrecheckedWork {
    memory: Memory,
    state: State,
}

struct OrgLockedWork {
    memory: Memory,
    state: State,
}

struct UsersLockedWork {
    memory: Memory,
    state: State,
    users: Vec<UserId>,
}

struct AuthorizedWork {
    memory: Memory,
    state: State,
    users: Vec<UserId>,
}

#[async_trait]
impl MembershipUnitOfWork for Memory {
    async fn begin_memberships(
        &self,
        _: OrganizationId,
    ) -> Result<Box<dyn MembershipTransaction>, Error> {
        Ok(Box::new(UncheckedWork {
            memory: self.clone(),
            state: self.0.lock().unwrap().clone(),
        }))
    }
}

#[async_trait]
impl MembershipTransaction for UncheckedWork {
    async fn authorize_leave(self: Box<Self>, actor: &Actor) -> Result<OwnMembership, Error> {
        if self.state.disabled.contains(&actor.user_id)
            || !self.state.members.contains_key(&actor.user_id)
        {
            return Err(Error::Forbidden);
        }
        Ok(OwnMembership::new(
            Box::new(AuthorizedWork {
                memory: self.memory,
                state: self.state,
                users: vec![actor.user_id],
            }),
            actor,
        ))
    }
    async fn precheck_admin(
        self: Box<Self>,
        actor: &Actor,
        _: OrganizationId,
    ) -> Result<
        Box<
            dyn PrecheckedAuthority<
                dyn UsersLockedAdminAuthority<dyn AuthorizedMembershipTransaction>,
            >,
        >,
        Error,
    > {
        if self.state.disabled.contains(&actor.user_id)
            || !self
                .state
                .members
                .get(&actor.user_id)
                .copied()
                .unwrap_or(false)
        {
            return Err(Error::Forbidden);
        }
        Ok(Box::new(PrecheckedWork {
            memory: self.memory,
            state: self.state,
        }))
    }
}

#[async_trait]
impl PrecheckedAuthority<dyn UsersLockedAdminAuthority<dyn AuthorizedMembershipTransaction>>
    for PrecheckedWork
{
    async fn lock_organization(
        self: Box<Self>,
    ) -> Result<
        Box<
            dyn OrganizationLockedAuthority<
                dyn UsersLockedAdminAuthority<dyn AuthorizedMembershipTransaction>,
            >,
        >,
        Error,
    > {
        Ok(Box::new(OrgLockedWork {
            memory: self.memory,
            state: self.state,
        }))
    }
}

#[async_trait]
impl OrganizationLockedAuthority<dyn UsersLockedAdminAuthority<dyn AuthorizedMembershipTransaction>>
    for OrgLockedWork
{
    async fn lock_users(
        self: Box<Self>,
        users: &[UserId],
    ) -> Result<Box<dyn UsersLockedAdminAuthority<dyn AuthorizedMembershipTransaction>>, Error>
    {
        Ok(Box::new(UsersLockedWork {
            memory: self.memory,
            state: self.state,
            users: users.to_vec(),
        }))
    }
}

#[async_trait]
impl UsersLockedAdminAuthority<dyn AuthorizedMembershipTransaction> for UsersLockedWork {
    async fn authorize_admin(
        self: Box<Self>,
        actor: &Actor,
        _: OrganizationId,
    ) -> Result<Box<dyn AuthorizedMembershipTransaction>, Error> {
        assert!(self.users.contains(&actor.user_id));
        if self.state.disabled.contains(&actor.user_id)
            || !self
                .state
                .members
                .get(&actor.user_id)
                .copied()
                .unwrap_or(false)
        {
            return Err(Error::Forbidden);
        }
        Ok(Box::new(AuthorizedWork {
            memory: self.memory,
            state: self.state,
            users: self.users,
        }))
    }
}

#[async_trait]
impl MembershipRepository for AuthorizedWork {
    async fn member_is_admin(&mut self, user: UserId) -> Result<bool, Error> {
        assert!(self.users.contains(&user));
        self.state
            .members
            .get(&user)
            .copied()
            .ok_or(Error::NotFound)
    }
    async fn has_other_active_admin(&mut self, excluded: UserId) -> Result<bool, Error> {
        Ok(self.state.members.iter().any(|(&user, &is_admin)| {
            user != excluded && is_admin && !self.state.disabled.contains(&user)
        }))
    }
    async fn set_admin(&mut self, user: UserId, is_admin: bool) -> Result<(), Error> {
        *self.state.members.get_mut(&user).ok_or(Error::NotFound)? = is_admin;
        Ok(())
    }
    async fn retire_sessions(&mut self, user: UserId) -> Result<(), Error> {
        self.state.retired.push(user);
        Ok(())
    }
    async fn remove_member(&mut self, user: UserId) -> Result<(), Error> {
        self.state.members.remove(&user).ok_or(Error::NotFound)?;
        Ok(())
    }
    async fn revoke_pending_invitations(
        &mut self,
        user: UserId,
    ) -> Result<Vec<InvitationId>, Error> {
        Ok(self
            .state
            .pending_invitations
            .remove(&user)
            .unwrap_or_default())
    }
}

#[async_trait]
impl TenantTransaction for AuthorizedWork {
    async fn notify(&mut self, _: &domain::Notification) -> Result<(), Error> {
        panic!("membership workflows do not publish notifications")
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

fn actor() -> Actor {
    Actor {
        user_id: Uuid::now_v7().into(),
        session_id: Uuid::now_v7().into(),
        correlation_id: Uuid::now_v7(),
    }
}

#[tokio::test]
async fn last_admin_is_protected_and_members_cannot_manage_membership() {
    let memory = Memory::default();
    let service = Memberships::new(Arc::new(memory.clone()));
    let org = Uuid::now_v7().into();
    let admin = actor();
    let member = actor();
    let initial = State {
        members: BTreeMap::from([(admin.user_id, true), (member.user_id, false)]),
        ..State::default()
    };
    *memory.0.lock().unwrap() = initial.clone();

    assert!(matches!(
        service.remove(&admin, org, admin.user_id).await,
        Err(Error::Conflict)
    ));
    assert!(matches!(
        service.change_role(&admin, org, admin.user_id, false).await,
        Err(Error::Conflict)
    ));
    assert!(matches!(
        service.remove(&member, org, admin.user_id).await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        service
            .change_role(&member, org, member.user_id, true)
            .await,
        Err(Error::Forbidden)
    ));
    assert_eq!(*memory.0.lock().unwrap(), initial);
}

#[tokio::test]
async fn real_admin_changes_retire_sessions_but_no_ops_and_removal_do_not() {
    let memory = Memory::default();
    let service = Memberships::new(Arc::new(memory.clone()));
    let org = Uuid::now_v7().into();
    let admin = actor();
    let member = actor();
    memory.0.lock().unwrap().members =
        BTreeMap::from([(admin.user_id, true), (member.user_id, false)]);

    service
        .change_role(&admin, org, admin.user_id, true)
        .await
        .unwrap();
    service
        .change_role(&admin, org, member.user_id, true)
        .await
        .unwrap();
    service
        .change_role(&admin, org, member.user_id, false)
        .await
        .unwrap();
    service
        .change_role(&admin, org, member.user_id, true)
        .await
        .unwrap();
    assert_eq!(
        service.remove(&admin, org, admin.user_id).await,
        Err(Error::Conflict)
    );
    service.leave(&admin, org).await.unwrap();
    let state = memory.0.lock().unwrap();
    assert_eq!(state.members, BTreeMap::from([(member.user_id, true)]));
    assert_eq!(state.retired, [member.user_id; 3]);
    assert_eq!(
        state.events,
        [
            ("membership.role_changed".into(), admin.user_id.into_uuid()),
            ("membership.role_changed".into(), member.user_id.into_uuid()),
            ("membership.role_changed".into(), member.user_id.into_uuid()),
            ("membership.role_changed".into(), member.user_id.into_uuid()),
            ("membership.left".into(), admin.user_id.into_uuid()),
        ]
    );
}

#[tokio::test]
async fn removal_revokes_pending_invitations_and_disabled_admins_do_not_satisfy_last_admin() {
    let memory = Memory::default();
    let service = Memberships::new(Arc::new(memory.clone()));
    let org = Uuid::now_v7().into();
    let active_admin = actor();
    let disabled_admin = actor();
    let member = actor();
    let pending_invite: InvitationId = Uuid::now_v7().into();
    *memory.0.lock().unwrap() = State {
        members: BTreeMap::from([
            (active_admin.user_id, true),
            (disabled_admin.user_id, true),
            (member.user_id, false),
        ]),
        disabled: BTreeSet::from([disabled_admin.user_id]),
        pending_invitations: BTreeMap::from([(member.user_id, vec![pending_invite])]),
        ..State::default()
    };

    assert_eq!(
        service
            .change_role(&active_admin, org, active_admin.user_id, false)
            .await,
        Err(Error::Conflict)
    );
    assert_eq!(
        service
            .remove(&active_admin, org, active_admin.user_id)
            .await,
        Err(Error::Conflict)
    );
    service
        .remove(&active_admin, org, disabled_admin.user_id)
        .await
        .unwrap();
    service
        .remove(&active_admin, org, member.user_id)
        .await
        .unwrap();

    let state = memory.0.lock().unwrap();
    assert_eq!(
        state.members,
        BTreeMap::from([(active_admin.user_id, true)])
    );
    assert!(state.pending_invitations.is_empty());
    assert_eq!(
        state.events,
        [
            (
                "membership.removed".into(),
                disabled_admin.user_id.into_uuid()
            ),
            ("invitation.revoked".into(), pending_invite.into_uuid()),
            ("membership.removed".into(), member.user_id.into_uuid()),
        ]
    );
}

#[tokio::test]
async fn leave_revokes_only_own_pending_invites_and_never_strands_an_enabled_admin() {
    let memory = Memory::default();
    let service = Memberships::new(Arc::new(memory.clone()));
    let org = Uuid::now_v7().into();
    let admin = actor();
    let member = actor();
    let disabled = actor();
    let invitation: InvitationId = Uuid::now_v7().into();
    let other_invitation = Uuid::now_v7().into();
    *memory.0.lock().unwrap() = State {
        members: BTreeMap::from([
            (admin.user_id, true),
            (member.user_id, false),
            (disabled.user_id, true),
        ]),
        disabled: BTreeSet::from([disabled.user_id]),
        pending_invitations: BTreeMap::from([
            (member.user_id, vec![invitation]),
            (admin.user_id, vec![other_invitation]),
        ]),
        ..State::default()
    };
    assert_eq!(service.leave(&admin, org).await, Err(Error::Conflict));
    assert_eq!(service.leave(&disabled, org).await, Err(Error::Forbidden));
    service.leave(&member, org).await.unwrap();
    assert_eq!(service.leave(&member, org).await, Err(Error::Forbidden));
    let state = memory.0.lock().unwrap();
    assert_eq!(
        state.members,
        BTreeMap::from([(admin.user_id, true), (disabled.user_id, true)])
    );
    assert_eq!(
        state.pending_invitations,
        BTreeMap::from([(admin.user_id, vec![other_invitation])])
    );
    assert_eq!(state.retired, []);
    assert_eq!(
        state.events,
        [
            ("invitation.revoked".into(), invitation.into_uuid()),
            ("membership.left".into(), member.user_id.into_uuid())
        ]
    );
}
