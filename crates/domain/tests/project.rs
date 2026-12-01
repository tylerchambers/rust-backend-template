#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

use domain::{Error, Project};
use uuid::Uuid;

#[test]
fn rejected_rename_preserves_every_project_field() {
    for (version, expected, name, error) in [
        (1, 0, "After", Error::Conflict),
        (1, 1, " ", Error::Invalid),
        (i64::MAX, i64::MAX, "After", Error::Conflict),
    ] {
        let mut project = Project {
            id: Uuid::now_v7().into(),
            organization_id: Uuid::now_v7().into(),
            name: "Before".into(),
            version,
            archived: false,
        };
        let before = project.clone();
        assert_eq!(project.rename(expected, name.into()), Err(error));
        assert_eq!(project.id, before.id);
        assert_eq!(project.organization_id, before.organization_id);
        assert_eq!(project.name, before.name);
        assert_eq!(project.version, before.version);
        assert_eq!(project.archived, before.archived);
    }
}

#[test]
fn project_rejects_invalid_names_and_stale_revisions() {
    let org = Uuid::now_v7();
    let id = Uuid::now_v7();
    assert!(Project::new(id.into(), org.into(), " ".into()).is_err());
    let mut p = Project::new(id.into(), org.into(), "Initial".into()).unwrap();
    assert_eq!(p.rename(0, "Next".into()), Err(Error::Conflict));
    assert_eq!(p.version, 1);
    p.rename(1, "Next".into()).unwrap();
    assert_eq!((p.name.as_str(), p.version), ("Next", 2));
}

#[test]
fn only_a_reviewed_transition_changes_status_and_archived_names_are_immutable() {
    let mut project = Project::new(
        Uuid::now_v7().into(),
        Uuid::now_v7().into(),
        "Original".into(),
    )
    .unwrap();
    project.set_archived(1, true).unwrap();
    assert_eq!(project.rename(2, "After".into()), Err(Error::Conflict));
    assert_eq!(project.set_archived(1, false), Err(Error::Conflict));
    assert_eq!(project.set_archived(2, true), Err(Error::Conflict));
    assert!(project.archived);
    assert_eq!((project.name.as_str(), project.version), ("Original", 2));
    project.set_archived(2, false).unwrap();
    project.rename(3, "Restored".into()).unwrap();
    assert!(!project.archived);
    assert_eq!((project.name.as_str(), project.version), ("Restored", 4));
}
