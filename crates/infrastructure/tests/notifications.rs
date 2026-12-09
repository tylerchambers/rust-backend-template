#![allow(
    clippy::unwrap_used,
    reason = "Unexpected test results must fail immediately"
)]

use application::authentication::IdentityRepository;
use application::authentication::LoginProof;
use application::invitations::Invitations;
use application::{Actor, Notifications, Organizations, Projects, Secrets};
use domain::{
    Error, NotificationAudience, NotificationFilter, NotificationPayload, NotificationState,
};
use infrastructure::postgres::Database;
use infrastructure::system::{SystemClock, SystemIds, SystemSecrets};
use std::sync::Arc;
use uuid::Uuid;

async fn login(db: &Database) -> (Actor, String) {
    let email = format!("{}@example.test", Uuid::now_v7());
    let link = db
        .issue_login(&email, &SystemSecrets)
        .await
        .unwrap()
        .0
        .token;
    let actor = db
        .consume_login(
            LoginProof::Token(&link),
            &SystemSecrets.token(),
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    (actor, email)
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "One ordered database journey retains shared notification state across assertions"
)]
async fn account_inbox_spans_organizations_with_filters_and_per_user_state() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let runtime = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
        .await
        .unwrap();
    let db = Arc::new(Database::new(runtime, &[17; 32]).unwrap());
    let (admin, _) = login(&db).await;
    let (member, _) = login(&db).await;
    let (invitee, invitee_email) = login(&db).await;
    let organizations = Organizations::new(db.clone(), Arc::new(SystemIds));
    let org = organizations
        .create(&admin, "Notifications".into())
        .await
        .unwrap();
    let projects = Projects::new(db.clone(), Arc::new(SystemIds), Arc::new(SystemClock));
    let project = projects.create(&admin, org, "Apollo".into()).await.unwrap();
    let notifications = Notifications::new(db.clone());

    let admin_page = notifications
        .list(&admin, None, NotificationFilter::Active)
        .await
        .unwrap();
    assert_eq!(admin_page.len(), 1);
    assert_eq!(
        admin_page[0].organization_name.as_deref(),
        Some("Notifications")
    );
    assert_eq!(admin_page[0].state, NotificationState::Unread);
    assert_eq!(
        admin_page[0].notification.subject_id,
        project.id.into_uuid()
    );
    assert_eq!(
        admin_page[0].notification.audience,
        NotificationAudience::Organization
    );
    assert_eq!(
        admin_page[0].notification.payload,
        NotificationPayload::ProjectCreated {
            project_name: "Apollo".into()
        }
    );
    let project_notification_id = admin_page[0].notification.id;
    assert_eq!(notifications.active_count(&admin).await.unwrap(), 1);
    assert_eq!(
        notifications
            .list(&member, None, NotificationFilter::Active)
            .await
            .unwrap(),
        [] as [application::notifications::NotificationView; 0]
    );
    assert_eq!(notifications.active_count(&member).await.unwrap(), 0);

    sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,false)")
        .bind(org.into_uuid())
        .bind(member.user_id.into_uuid())
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(notifications.active_count(&member).await.unwrap(), 1);
    notifications
        .mark_read(&member, project_notification_id)
        .await
        .unwrap();
    notifications
        .mark_read(&member, project_notification_id)
        .await
        .unwrap();
    assert_eq!(notifications.active_count(&member).await.unwrap(), 1);
    assert_eq!(notifications.active_count(&admin).await.unwrap(), 1);
    assert_eq!(
        notifications
            .list(&member, None, NotificationFilter::Active)
            .await
            .unwrap()[0]
            .state,
        NotificationState::Read
    );

    notifications
        .dismiss(&member, project_notification_id)
        .await
        .unwrap();
    notifications
        .dismiss(&member, project_notification_id)
        .await
        .unwrap();
    assert_eq!(notifications.active_count(&member).await.unwrap(), 0);
    assert_eq!(
        notifications
            .list(&member, None, NotificationFilter::Active)
            .await
            .unwrap(),
        [] as [application::notifications::NotificationView; 0]
    );
    let dismissed = notifications
        .list(&member, None, NotificationFilter::Dismissed)
        .await
        .unwrap();
    assert_eq!(dismissed.len(), 1);
    assert_eq!(dismissed[0].state, NotificationState::Dismissed);
    assert_eq!(
        notifications
            .list(&member, None, NotificationFilter::All)
            .await
            .unwrap(),
        dismissed
    );
    assert_eq!(
        notifications
            .mark_read(&member, project_notification_id)
            .await,
        Err(Error::Conflict)
    );

    let invitations = Invitations::new(db.clone(), Arc::new(SystemIds), Arc::new(SystemClock));
    let invitation = invitations
        .invite(&admin, org, &invitee_email, false)
        .await
        .unwrap();
    let offers = notifications
        .list(&invitee, None, NotificationFilter::Active)
        .await
        .unwrap();
    assert!(
        matches!(&offers[..], [row] if row.notification.subject_id == invitation.into_uuid()
        && row.notification.audience == NotificationAudience::Mailbox)
    );
    let offered = offers[0].notification.id;
    assert_eq!(
        notifications.dismiss(&member, offered).await,
        Err(Error::NotFound)
    );
    notifications.mark_read(&invitee, offered).await.unwrap();
    assert_eq!(notifications.active_count(&invitee).await, Ok(1));
    notifications.dismiss(&invitee, offered).await.unwrap();
    assert_eq!(notifications.active_count(&invitee).await, Ok(0));
    let dismissed_offer = notifications
        .list(&invitee, None, NotificationFilter::Dismissed)
        .await
        .unwrap();
    assert!(matches!(&dismissed_offer[..], [row] if row.notification.id == offered));
    invitations.accept(&invitee, invitation).await.unwrap();
    assert_eq!(
        notifications.mark_read(&invitee, offered).await,
        Err(Error::Conflict)
    );
    let history = notifications
        .list(&invitee, None, NotificationFilter::Dismissed)
        .await
        .unwrap();
    assert!(
        matches!(&history[..], [row] if row.notification.id == offered
        && row.notification.audience == NotificationAudience::User(invitee.user_id))
    );

    let admin_page = notifications
        .list(&admin, None, NotificationFilter::Active)
        .await
        .unwrap();
    assert_eq!(admin_page.len(), 2);
    let accepted = admin_page
        .iter()
        .find(|view| view.notification.subject_id == invitation.into_uuid())
        .unwrap();
    assert_eq!(
        accepted.notification.audience,
        NotificationAudience::User(admin.user_id)
    );
    assert_eq!(accepted.notification.actor_id, invitee.user_id);
    assert_eq!(
        accepted.notification.payload,
        NotificationPayload::InvitationAccepted {
            invitee_email,
            is_admin: false,
        }
    );
    assert_eq!(
        notifications
            .mark_read(&invitee, accepted.notification.id)
            .await,
        Err(Error::NotFound)
    );
    let invitee_page = notifications
        .list(&invitee, None, NotificationFilter::Active)
        .await
        .unwrap();
    assert_eq!(invitee_page.len(), 1);
    assert_eq!(
        invitee_page[0].notification.subject_id,
        project.id.into_uuid()
    );

    let other_org = organizations
        .create(&admin, "Elsewhere".into())
        .await
        .unwrap();
    let other_project = projects
        .create(&admin, other_org, "Zephyr".into())
        .await
        .unwrap();
    let across_organizations = notifications
        .list(&admin, None, NotificationFilter::Active)
        .await
        .unwrap();
    assert_eq!(across_organizations.len(), 3);
    assert_eq!(
        across_organizations[0].notification.subject_id,
        other_project.id.into_uuid()
    );
    assert_eq!(
        across_organizations[0].organization_name.as_deref(),
        Some("Elsewhere")
    );

    organizations.set_archived(&admin, org, true).await.unwrap();
    let retained: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM notifications WHERE organization_id=$1),\
         (SELECT count(*) FROM notification_user_states WHERE notification_id=$2)",
    )
    .bind(org.into_uuid())
    .bind(project_notification_id.into_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retained, (3, 1));
    assert_eq!(notifications.active_count(&invitee).await.unwrap(), 0);
    assert_eq!(
        notifications
            .dismiss(&invitee, project_notification_id)
            .await,
        Err(Error::NotFound)
    );
    assert_eq!(
        notifications
            .list(&admin, None, NotificationFilter::All)
            .await
            .unwrap()
            .len(),
        2 // The unrelated project and the admin's own private invitation notice.
    );
    organizations
        .set_archived(&admin, org, false)
        .await
        .unwrap();
    assert_eq!(
        notifications
            .list(&member, None, NotificationFilter::Dismissed)
            .await
            .unwrap(),
        dismissed
    );
}
