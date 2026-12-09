use application::{Actor, Projects};
use domain::{Error, OrganizationId};

/// Identical observable application/port contract for memory and PostgreSQL.
pub async fn project_contract(
    service: &Projects,
    member: &Actor,
    stranger: &Actor,
    org: OrganizationId,
) {
    let created = service
        .create(member, org, "Contract project".into())
        .await
        .unwrap();
    assert_eq!(created.organization_id, org);
    assert_eq!(created.version, 1);
    let renamed = service
        .rename(member, org, created.id, 1, "Renamed".into())
        .await
        .unwrap();
    assert_eq!(renamed.version, 2);
    assert_eq!(renamed.name, "Renamed");
    let detail = service.get(member, org, created.id).await.unwrap();
    assert_eq!(detail.id, created.id);
    assert_eq!(detail.organization_id, org);
    assert_eq!(detail.name, renamed.name);
    assert_eq!(detail.version, renamed.version);
    assert_eq!(detail.archived, renamed.archived);
    assert!(matches!(
        service
            .rename(member, org, created.id, 1, "Stale".into())
            .await,
        Err(Error::Conflict)
    ));
    assert!(matches!(
        service.create(stranger, org, "Forbidden".into()).await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        service.create(member, org, String::new()).await,
        Err(Error::Invalid)
    ));
    let rows = service.list(member, org, None, false).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Renamed");
    assert_eq!(rows[0].version, 2);
    assert!(
        service
            .list(member, org, Some(created.id), false)
            .await
            .unwrap()
            .is_empty()
    );
    let archived = service
        .set_archived(member, org, created.id, 2, true)
        .await
        .unwrap();
    assert!(archived.archived);
    assert_eq!(archived.version, 3);
    assert!(
        service
            .list(member, org, None, false)
            .await
            .unwrap()
            .is_empty()
    );
    let archived_rows = service.list(member, org, None, true).await.unwrap();
    assert_eq!(archived_rows.len(), 1);
    assert_eq!(archived_rows[0].id, created.id);
    assert_eq!(archived_rows[0].version, archived.version);
    assert!(matches!(
        service
            .rename(member, org, created.id, 3, "No".into())
            .await,
        Err(Error::Conflict)
    ));
    assert!(matches!(
        service
            .set_archived(member, org, created.id, 2, false)
            .await,
        Err(Error::Conflict)
    ));
    assert!(matches!(
        service
            .set_archived(stranger, org, created.id, 3, false)
            .await,
        Err(Error::Forbidden)
    ));
    let active = service
        .set_archived(member, org, created.id, 3, false)
        .await
        .unwrap();
    assert!(!active.archived);
    assert_eq!(active.version, 4);
    assert!(
        service
            .list(member, org, None, true)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        service.list(member, org, None, false).await.unwrap()[0].version,
        active.version
    );
    assert_session_constraints(service, member, stranger, org, created.id).await;
    assert_search_constraints(service, member, stranger, org).await;
}

async fn assert_session_constraints(
    service: &Projects,
    member: &Actor,
    stranger: &Actor,
    org: OrganizationId,
    project: domain::ProjectId,
) {
    let wrong_session = Actor {
        session_id: stranger.session_id,
        ..*member
    };
    assert!(matches!(
        service
            .set_archived(&wrong_session, org, project, 4, true)
            .await,
        Err(Error::Unauthenticated)
    ));
    assert!(matches!(
        service.list(&wrong_session, org, None, false).await,
        Err(Error::Unauthenticated)
    ));
}

async fn assert_search_constraints(
    service: &Projects,
    member: &Actor,
    stranger: &Actor,
    org: OrganizationId,
) {
    assert!(matches!(
        service.search(stranger, org, "Ren", None, true).await,
        Err(Error::Forbidden)
    ));
    for invalid in ["", "  ", "name\n", &"a".repeat(121)] {
        assert!(matches!(
            service.search(member, org, invalid, None, false).await,
            Err(Error::Invalid)
        ));
    }
}
