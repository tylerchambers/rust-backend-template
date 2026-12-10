#![allow(clippy::unwrap_used, reason = "Fail the test at the violated contract")]
use infrastructure::postgres::Database;
use uuid::Uuid;

async fn database() -> Database {
    let url = std::env::var("TEST_DATABASE_URL").unwrap();
    let owner = sqlx::PgPool::connect(&url).await.unwrap();
    migrate::migrate(&owner).await.unwrap();
    let runtime = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
        .await
        .unwrap();
    let role: (String, bool, bool) = sqlx::query_as(
        "SELECT rolname,rolsuper,rolbypassrls FROM pg_roles WHERE rolname=current_user",
    )
    .fetch_one(&runtime)
    .await
    .unwrap();
    assert_eq!(role, ("template_app".into(), false, false));
    Database::new(runtime, &[18; 32]).unwrap()
}

#[tokio::test]
async fn registered_audience_and_namespace_cannot_be_reassigned() {
    let db = database().await;
    let id = Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO federation_connections(id,namespace) VALUES ($1,'urn:public')")
        .bind(&id)
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(
        sqlx::query("UPDATE federation_connections SET organization_id=$2 WHERE id=$1")
            .bind(&id)
            .bind(Uuid::now_v7())
            .execute(&db.pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("DELETE FROM federation_connections WHERE id=$1")
            .bind(&id)
            .execute(&db.pool)
            .await
            .is_err()
    );
}
use application::{
    Actor, Secrets,
    authentication::{IdentityRepository, LoginProof, SignInDetails},
    federation::{FederationOutcome, FederationRepository, Finalize, MailboxIntent},
    federation_flow::{Connection, Purpose, VerifiedSubject},
};
use domain::Error;
use infrastructure::system::SystemSecrets;

fn connection(org: Option<Uuid>) -> Connection {
    let id = Uuid::now_v7().to_string();
    Connection {
        id: id.clone(),
        label: "Work".into(),
        namespace: format!("urn:{id}"),
        organization: org.map(Into::into),
    }
}
fn subject(c: &Connection, s: &str) -> VerifiedSubject {
    VerifiedSubject {
        namespace: c.namespace.clone(),
        subject: s.into(),
        label: Some("User".into()),
    }
}
fn finish<'a>(
    c: &'a Connection,
    s: &'a VerifiedSubject,
    p: Purpose,
    a: Option<&'a Actor>,
    token: &'a str,
) -> Finalize<'a> {
    Finalize {
        connection: c,
        identity: s,
        purpose: p,
        actor: a,
        browser: "test-browser",
        session_token: token,
        correlation: Uuid::now_v7(),
        details: SignInDetails::UNKNOWN,
        expires_at: jiff::Timestamp::now()
            .checked_add(jiff::Span::new().minutes(10))
            .unwrap(),
    }
}
async fn login(
    db: &Database,
    email: &str,
    intent: Option<(MailboxIntent<'_>, Option<&Actor>)>,
) -> Actor {
    let ch = match intent {
        Some((i, a)) => {
            db.issue_mailbox(
                a,
                i,
                &domain::EmailAddress::parse(email).unwrap(),
                "test-browser",
                &SystemSecrets,
            )
            .await
            .unwrap()
            .0
        }
        None => db.issue_login(email, &SystemSecrets).await.unwrap().0,
    };
    db.consume_login(
        LoginProof::Token(&ch.token),
        &SystemSecrets.token(),
        SignInDetails::UNKNOWN,
    )
    .await
    .unwrap()
}
#[tokio::test]
async fn unknown_subject_needs_exact_mailbox_ceremony_and_confirmation_once() {
    let db = database().await;
    let c = connection(None);
    db.register_connection(&c).await.unwrap();
    let mut s = subject(&c, "github:123");
    s.label = None;
    let token = SystemSecrets.token();
    let FederationOutcome::Pending(id) = db
        .finalize(finish(&c, &s, Purpose::SignIn, None, &token))
        .await
        .unwrap()
    else {
        panic!("unexpected session")
    };
    assert!(db.authenticate(&token).await.is_err());
    assert!(db.pending(id, "wrong").await.is_err());
    assert_eq!(
        db.pending(id, "test-browser")
            .await
            .unwrap()
            .label
            .as_deref(),
        Some("github:123"),
        "a provider without a profile label still identifies the account under review"
    );
    let email = format!("{id}@example.test");
    let verified = login(&db, &email, Some((MailboxIntent::Pending(id), None))).await;
    let other = login(&db, &email, None).await;
    assert!(
        db.confirm_pending(id, "test-browser", &other)
            .await
            .is_err()
    );
    assert!(db.confirm_pending(id, "wrong", &verified).await.is_err());
    let (a, b) = tokio::join!(
        db.confirm_pending(id, "test-browser", &verified),
        db.confirm_pending(id, "test-browser", &verified)
    );
    assert_ne!(a.is_ok(), b.is_ok(), "{a:?} {b:?}");
    let links = db.methods(&verified).await.unwrap();
    assert_eq!(links.len(), 1);
    let mut renamed = subject(&c, "github:123");
    renamed.label = Some("renamed-account".into());
    let FederationOutcome::Issued(actor) = db
        .finalize(finish(&c, &renamed, Purpose::SignIn, None, &token))
        .await
        .unwrap()
    else {
        panic!("expected returning session")
    };
    assert_eq!(actor.user_id, verified.user_id);
    assert!(db.disconnect(&verified, links[0].id).await.is_err());
    let confirmed = login(
        &db,
        &email,
        Some((MailboxIntent::Disconnect(links[0].id), Some(&verified))),
    )
    .await;
    db.disconnect(&confirmed, links[0].id).await.unwrap();
    assert!(matches!(
        db.authenticate(&token).await,
        Err(Error::Unauthenticated)
    ));
    assert!(db.methods(&verified).await.unwrap().is_empty());
}
async fn organization(db: &Database, a: &Actor) -> Uuid {
    let org = Uuid::now_v7();
    let mut tx = db.begin_tenant(org).await.unwrap();
    sqlx::query("INSERT INTO organizations(id,name) VALUES($1,'Federated')")
        .bind(org)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,true)")
        .bind(org)
        .bind(a.user_id.into_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    org
}
#[tokio::test]
async fn tested_admin_can_enforce_replace_and_reset_but_work_session_is_scoped() {
    let db = database().await;
    let email = format!("{}@example.test", Uuid::now_v7());
    let actor = login(&db, &email, None).await;
    let org = organization(&db, &actor).await;
    let c = connection(Some(org));
    let replacement = connection(Some(org));
    for x in [&c, &replacement] {
        db.register_connection(x).await.unwrap();
    }
    let s = subject(&c, "original");
    let r = subject(&replacement, "updated");
    let token = SystemSecrets.token();
    assert!(
        db.set_policy(&actor, org.into(), Some(&c.id))
            .await
            .is_err()
    );
    let tested = login(
        &db,
        &email,
        Some((MailboxIntent::Test(&c.id), Some(&actor))),
    )
    .await;
    db.finalize(finish(&c, &s, Purpose::Test, Some(&tested), &token))
        .await
        .unwrap();
    db.set_policy(&tested, org.into(), Some(&c.id))
        .await
        .unwrap();
    let FederationOutcome::Issued(scoped) = db
        .finalize(finish(&c, &s, Purpose::SignIn, None, &token))
        .await
        .unwrap()
    else {
        panic!("expected scoped session")
    };
    assert!(db.methods(&scoped).await.is_err());
    assert!(db.set_policy(&scoped, org.into(), None).await.is_err());
    let switched = login(
        &db,
        &email,
        Some((MailboxIntent::Test(&replacement.id), Some(&tested))),
    )
    .await;
    db.finalize(finish(
        &replacement,
        &r,
        Purpose::Test,
        Some(&switched),
        &token,
    ))
    .await
    .unwrap();
    assert!(
        db.set_policy(&switched, org.into(), Some(&replacement.id))
            .await
            .is_err()
    );
    db.finalize(finish(&c, &s, Purpose::Unlock, Some(&switched), &token))
        .await
        .unwrap();
    db.set_policy(&switched, org.into(), Some(&replacement.id))
        .await
        .unwrap();
    assert_eq!(
        db.required_connection(org.into()).await.unwrap(),
        Some(replacement.id.clone())
    );
    assert!(
        db.finalize(finish(
            &c,
            &s,
            Purpose::SignIn,
            None,
            &SystemSecrets.token()
        ))
        .await
        .is_err()
    );
    db.reset_binding(&switched, org.into(), switched.user_id, &replacement.id)
        .await
        .unwrap();
    assert!(db.set_policy(&switched, org.into(), None).await.is_err());
    assert!(
        db.recover_policy(&token, org.into(), "Ticket", Uuid::now_v7())
            .await
            .is_err()
    );
}
#[tokio::test]
async fn competing_accounts_cannot_transfer_a_public_subject() {
    let db = database().await;
    let c = connection(None);
    db.register_connection(&c).await.unwrap();
    let mut contenders = vec![];
    for _ in 0..2 {
        let email = format!("{}@example.test", Uuid::now_v7());
        let a = login(&db, &email, None).await;
        contenders.push(login(&db, &email, Some((MailboxIntent::Link(&c.id), Some(&a)))).await);
    }
    let subject = subject(&c, "stable");
    let token = SystemSecrets.token();
    let (left, right) = tokio::join!(
        db.finalize(finish(
            &c,
            &subject,
            Purpose::Link,
            Some(&contenders[0]),
            &token
        )),
        db.finalize(finish(
            &c,
            &subject,
            Purpose::Link,
            Some(&contenders[1]),
            &token
        ))
    );
    assert!(matches!(
        (&left, &right),
        (Ok(FederationOutcome::Linked), Err(Error::Conflict))
            | (Err(Error::Conflict), Ok(FederationOutcome::Linked))
    ));
    let winner = &contenders[usize::from(right.is_ok())];
    let FederationOutcome::Issued(issued) = db
        .finalize(finish(&c, &subject, Purpose::SignIn, None, &token))
        .await
        .unwrap()
    else {
        panic!("missing account")
    };
    assert_eq!(issued.user_id, winner.user_id);
    // The original link must survive a mailbox rename but not deletion. Use the
    // same tombstone transition as the account lifecycle service.
    sqlx::query("UPDATE users SET email=$2 WHERE id=$1")
        .bind(winner.user_id.into_uuid())
        .bind(format!("{}@example.test", Uuid::now_v7()))
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(db.methods(winner).await.unwrap().len(), 1);
    sqlx::query("UPDATE users SET disabled=true WHERE id=$1")
        .bind(winner.user_id.into_uuid())
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(matches!(
        db.finalize(finish(
            &c,
            &subject,
            Purpose::SignIn,
            None,
            &SystemSecrets.token()
        ))
        .await,
        Err(Error::Unauthenticated)
    ));
    sqlx::query("UPDATE users SET email=NULL WHERE id=$1")
        .bind(winner.user_id.into_uuid())
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(matches!(
        db.finalize(finish(
            &c,
            &subject,
            Purpose::SignIn,
            None,
            &SystemSecrets.token()
        ))
        .await,
        Ok(FederationOutcome::Pending(_))
    ));
}

#[tokio::test]
async fn an_invitation_allows_enrollment_but_is_never_accepted_by_federation() {
    let db = database().await;
    let admin = login(&db, &format!("{}@example.test", Uuid::now_v7()), None).await;
    let org = organization(&db, &admin).await;
    let c = connection(Some(org));
    db.register_connection(&c).await.unwrap();
    let identity = subject(&c, "invited-worker");
    let token = SystemSecrets.token();
    let FederationOutcome::Pending(id) = db
        .finalize(finish(&c, &identity, Purpose::SignIn, None, &token))
        .await
        .unwrap()
    else {
        panic!("expected pending")
    };
    let email = format!("{id}@example.test");
    let actor = login(&db, &email, Some((MailboxIntent::Pending(id), None))).await;
    assert_eq!(
        db.confirm_pending(id, "test-browser", &actor).await,
        Err(Error::Forbidden)
    );
    let invitation = Uuid::now_v7();
    let mut tx = db.begin_tenant(org).await.unwrap();
    sqlx::query(
        "INSERT INTO invitations(id,organization_id,invited_by_user_id,email,is_admin,expires_at)
            VALUES($1,$2,$3,$4,false,clock_timestamp()+interval '1 day')",
    )
    .bind(invitation)
    .bind(org)
    .bind(admin.user_id.into_uuid())
    .bind(&email)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    db.confirm_pending(id, "test-browser", &actor)
        .await
        .unwrap();
    let FederationOutcome::Issued(scoped) = db
        .finalize(finish(&c, &identity, Purpose::SignIn, None, &token))
        .await
        .unwrap()
    else {
        panic!("expected scoped session")
    };
    let mut tx = db.begin_tenant(org).await.unwrap();
    let state: (bool, bool, bool) = sqlx::query_as(
        "SELECT EXISTS(SELECT
            FROM invitations
            WHERE id=$1
            AND accepted_at IS NULL), EXISTS(SELECT
            FROM memberships
            WHERE organization_id=$2
            AND user_id=$3), EXISTS(SELECT
            FROM session_work_proofs p
            JOIN sessions s
            ON s.id=p.session_id
            WHERE p.session_id=$4
            AND s.work_organization_id=$2
            AND p.expires_at<=s.expires_at
            AND p.expires_at<=p.proved_at+interval '8 hours')",
    )
    .bind(invitation)
    .bind(org)
    .bind(actor.user_id.into_uuid())
    .bind(scoped.session_id.into_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(state, (true, false, true));
    sqlx::query("UPDATE invitations SET revoked_at=clock_timestamp() WHERE id=$1")
        .bind(invitation)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(matches!(
        db.finalize(finish(
            &c,
            &identity,
            Purpose::SignIn,
            None,
            &SystemSecrets.token()
        ))
        .await,
        Err(Error::Forbidden)
    ));
}

#[tokio::test]
async fn operator_recovery_removes_only_the_named_policy_and_audits_the_reason() {
    let db = database().await;
    let a = login(&db, &format!("{}@example.test", Uuid::now_v7()), None).await;
    let org = organization(&db, &a).await;
    let other = organization(&db, &a).await;
    for o in [org, other] {
        let c = connection(Some(o));
        db.register_connection(&c).await.unwrap();
        let mut tx = db.begin_tenant(o).await.unwrap();
        sqlx::query(
            "INSERT INTO organization_sso_policies(organization_id,connection_id) VALUES($1,$2)",
        )
        .bind(o)
        .bind(c.id)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let owner = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let operator = Uuid::now_v7();
    let token = SystemSecrets.token();
    let correlation = Uuid::now_v7();
    sqlx::query("INSERT INTO platform_operators(id,email) VALUES($1,$2)")
        .bind(operator)
        .bind(format!("{operator}@example.test"))
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query("INSERT INTO operator_sessions(token_hash,operator_id) VALUES($1,$2)")
        .bind(infrastructure::postgres::token_hash(&token))
        .bind(operator)
        .execute(&owner)
        .await
        .unwrap();
    assert_eq!(
        db.recover_policy(&token, org.into(), "  ", correlation)
            .await,
        Err(Error::Invalid)
    );
    db.recover_policy(&token, org.into(), "Work issuer offline", correlation)
        .await
        .unwrap();
    assert!(db.required_connection(org.into()).await.unwrap().is_none());
    assert!(
        db.required_connection(other.into())
            .await
            .unwrap()
            .is_some()
    );
    let event: (Uuid, Uuid, String) = sqlx::query_as(
        "SELECT operator_id,organization_id,reason
            FROM operator_audit_events
            WHERE correlation_id=$1
            AND action='organization.sso_recovered'",
    )
    .bind(correlation)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(event, (operator, org, "Work issuer offline".into()));
    assert!(db.authenticate(&token).await.is_err());
}
#[tokio::test]
async fn expiration_at_the_audit_barrier_rolls_back_the_link_and_its_evidence() {
    use std::time::Duration;
    let db = database().await;
    let c = connection(None);
    db.register_connection(&c).await.unwrap();
    let email = format!("{}@example.test", Uuid::now_v7());
    let actor = login(&db, &email, None).await;
    let actor = login(
        &db,
        &email,
        Some((MailboxIntent::Link(&c.id), Some(&actor))),
    )
    .await;
    let owner = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let mut barrier = owner.begin().await.unwrap();
    sqlx::query("LOCK TABLE federation_audit IN SHARE MODE")
        .execute(&mut *barrier)
        .await
        .unwrap();
    let (pid, deadline): (i32, jiff_sqlx::Timestamp) =
        sqlx::query_as("SELECT pg_backend_pid(),clock_timestamp()+interval '2 seconds'")
            .fetch_one(&mut *barrier)
            .await
            .unwrap();
    let label = Uuid::now_v7().to_string();
    let mut options = db.pool.connect_options().as_ref().clone();
    options = options.application_name(&label);
    let db2 = Database::new(
        sqlx::PgPool::connect_with(options).await.unwrap(),
        &[18; 32],
    )
    .unwrap();
    let contender = actor.clone();
    let copy = c.clone();
    let due = deadline.to_jiff();
    let change = tokio::spawn(async move {
        let subject = subject(&copy, "expiring");
        let token = SystemSecrets.token();
        let mut command = finish(&copy, &subject, Purpose::Link, Some(&contender), &token);
        command.expires_at = due;
        db2.finalize(command).await.map(|_| ())
    });
    tokio::time::timeout(Duration::from_secs(5),async {
        loop {
            let waiting:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM pg_stat_activity WHERE application_name=$1 AND $2=ANY(pg_blocking_pids(pid)))").bind(&label).bind(pid).fetch_one(&owner).await.unwrap();
            if waiting {break;} tokio::task::yield_now().await;
        }
    }).await.unwrap();
    sqlx::query("SELECT pg_sleep(greatest(0,extract(epoch FROM $1::timestamptz-clock_timestamp()))::double precision)").bind(deadline).execute(&mut *barrier).await.unwrap();
    barrier.commit().await.unwrap();
    assert_eq!(change.await.unwrap(), Err(Error::Unauthenticated));
    assert!(db.methods(&actor).await.unwrap().is_empty());
    let audit: i64 =
        sqlx::query_scalar("SELECT count(*) FROM federation_audit WHERE connection_id=$1")
            .bind(&c.id)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(audit, 0);
    // The failed transaction did not spend mailbox evidence. A separately
    // verified fresh callback may still connect while its own evidence is live.
    assert!(matches!(
        db.finalize(finish(
            &c,
            &subject(&c, "expiring"),
            Purpose::Link,
            Some(&actor),
            &SystemSecrets.token()
        ))
        .await,
        Ok(FederationOutcome::Linked)
    ));
}
