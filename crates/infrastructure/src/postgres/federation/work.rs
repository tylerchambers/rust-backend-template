use super::{
    Actor, Error, FederationOutcome, Finalize, Tx, Uuid, WorkAction, admin, anchor, local_actor,
    storage,
};

/// Organization lock serializes invitation, membership, reset and policy writes.
/// Eligibility is not membership: this lookup never accepts the invitation.
pub(super) async fn eligible(
    tx: &mut Tx<'_>,
    org: Uuid,
    user: Uuid,
    email: &str,
) -> Result<(), Error> {
    let ok: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT
            FROM memberships
            WHERE organization_id=$1
            AND user_id=$2)
            OR EXISTS(SELECT
            FROM invitations
            WHERE organization_id=$1
            AND email=$3
            AND num_nonnulls(accepted_at,declined_at,revoked_at)=0
            AND expires_at>clock_timestamp())",
    )
    .bind(org)
    .bind(user)
    .bind(email)
    .fetch_one(&mut **tx)
    .await
    .map_err(storage)?;
    if ok { Ok(()) } else { Err(Error::Forbidden) }
}
pub(super) async fn enroll(
    tx: &mut Tx<'_>,
    org: Uuid,
    user: Uuid,
    c: &str,
    namespace: &str,
    subject: &str,
) -> Result<Uuid, Error> {
    anchor(tx, user).await?;
    sqlx::query(
        "INSERT INTO work_bindings(organization_id,user_id,connection_id,namespace,subject)
            VALUES($1,$2,$3,$4,$5)
            ON CONFLICT DO NOTHING",
    )
    .bind(org)
    .bind(user)
    .bind(c)
    .bind(namespace)
    .bind(subject)
    .execute(&mut **tx)
    .await
    .map_err(storage)?;
    // An existing exact binding is fine, but neither a subject nor a member can
    // be silently reassigned. Both conflicts are deliberately indistinguishable.
    sqlx::query_scalar(
        "SELECT id
            FROM work_bindings
            WHERE organization_id=$1
            AND user_id=$2
            AND connection_id=$3
            AND subject=$4",
    )
    .bind(org)
    .bind(user)
    .bind(c)
    .bind(subject)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?
    .ok_or(Error::Conflict)
}
pub(super) async fn attach(
    tx: &mut Tx<'_>,
    org: Uuid,
    c: &str,
    binding: Uuid,
    a: &Actor,
    tested: bool,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO session_work_proofs(
            session_id,user_id,organization_id,connection_id,binding_id,proved_at,expires_at,tested)
         SELECT id,user_id,$3,$4,$5,statement_timestamp(),
            least(expires_at,statement_timestamp()+interval '8 hours'),$6
         FROM sessions WHERE id=$1 AND user_id=$2
         ON CONFLICT(session_id,organization_id,connection_id) DO UPDATE SET
            binding_id=EXCLUDED.binding_id,proved_at=EXCLUDED.proved_at,
            expires_at=EXCLUDED.expires_at,tested=EXCLUDED.tested",
    )
    .bind(a.session_id.into_uuid())
    .bind(a.user_id.into_uuid())
    .bind(org)
    .bind(c)
    .bind(binding)
    .bind(tested)
    .execute(&mut **tx)
    .await
    .map_err(storage)?;
    Ok(())
}
pub(super) async fn allowed_connection(tx: &mut Tx<'_>, org: Uuid, c: &str) -> Result<(), Error> {
    if admin::current(tx, org)
        .await?
        .is_some_and(|required| required != c)
    {
        return Err(Error::Forbidden);
    }
    Ok(())
}
pub(super) async fn prove(
    tx: &mut Tx<'_>,
    c: &Finalize<'_>,
    org: Uuid,
    actor: &Actor,
    action: WorkAction,
) -> Result<(FederationOutcome, &'static str), Error> {
    let email = local_actor(tx, actor).await?;
    let user = actor.user_id.into_uuid();
    eligible(tx, org, user, &email).await?;
    if matches!(action, WorkAction::Test) {
        admin::member_admin(tx, org, user).await?;
    }
    let binding = match action {
        WorkAction::Enroll | WorkAction::Test => {
            enroll(
                tx,
                org,
                user,
                &c.connection.id,
                &c.identity.namespace,
                &c.identity.subject,
            )
            .await?
        }
        WorkAction::Unlock(binding) => binding,
    };
    attach(
        tx,
        org,
        &c.connection.id,
        binding,
        actor,
        matches!(action, WorkAction::Test),
    )
    .await?;
    let event = match action {
        WorkAction::Test => "tested",
        WorkAction::Enroll => "enrolled",
        WorkAction::Unlock(_) => "unlocked",
    };
    Ok((FederationOutcome::Unlocked, event))
}
