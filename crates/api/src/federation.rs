use crate::{
    cookies::{cookie, csrf_cookie, federation_cookie, session_cookie},
    error::{ApiError, ErrorBody},
    extractors::CorrelationId,
    state::State,
};
use application::{
    Actor,
    authentication::SignInDetails,
    federation::FederationOutcome,
    federation_flow::{Callback, Purpose},
};
use axum::{
    Json, Router,
    extract::{Path, State as Extract},
    http::{HeaderMap, HeaderValue, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use domain::Error;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

pub(crate) fn routes() -> Router<State> {
    Router::new()
        .route("/v1/auth/connections", get(public_connections))
        .route(
            "/v1/auth/federation/{connection}/start",
            post(start_federation),
        )
        .route(
            "/v1/auth/federation/{connection}/callback",
            get(federation_landing).post(finish_federation),
        )
}

#[derive(Serialize, ToSchema)]
pub struct PublicConnection {
    id: String,
    label: String,
}
#[utoipa::path(get,path="/v1/auth/connections",responses((status=200,description="Enabled public customer connections",body=Vec<PublicConnection>),(status="default",description="Request failed",body=ErrorBody)))]
pub(crate) async fn public_connections(
    Extract(state): Extract<State>,
) -> Json<Vec<PublicConnection>> {
    Json(
        state
            .federation
            .iter()
            .flat_map(|flow| flow.providers.connections())
            .filter(|c| c.organization.is_none())
            .map(|c| PublicConnection {
                id: c.id,
                label: c.label,
            })
            .collect(),
    )
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct StartFederationRequest {
    purpose: BrowserPurpose,
    organization_id: Option<Uuid>,
}
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BrowserPurpose {
    SignIn,
    Link,
    Enroll,
    Unlock,
    Test,
}
impl From<BrowserPurpose> for Purpose {
    fn from(p: BrowserPurpose) -> Self {
        match p {
            BrowserPurpose::SignIn => Self::SignIn,
            BrowserPurpose::Link => Self::Link,
            BrowserPurpose::Enroll => Self::Enroll,
            BrowserPurpose::Unlock => Self::Unlock,
            BrowserPurpose::Test => Self::Test,
        }
    }
}
#[derive(Serialize, ToSchema)]
pub struct AuthorizationRedirect {
    url: String,
}
async fn current_actor(
    state: &State,
    headers: &HeaderMap,
    correlation: Uuid,
) -> Result<Option<Actor>, Error> {
    let Some(token) = cookie(headers, "__Host-session") else {
        return Ok(None);
    };
    match state.auth.authenticate(&token).await {
        Ok(mut actor) => {
            actor.correlation_id = correlation;
            Ok(Some(actor))
        }
        Err(Error::Unauthenticated) => Ok(None),
        Err(e) => Err(e),
    }
}
#[utoipa::path(post,path="/v1/auth/federation/{connection}/start",params(("connection"=String,Path),("Origin"=String,Header),("x-csrf-token"=String,Header)),request_body=StartFederationRequest,responses((status=200,description="Navigate to the registered identity provider",body=AuthorizationRedirect),(status="default",description="Request failed",body=ErrorBody)))]
pub(crate) async fn start_federation(
    Extract(state): Extract<State>,
    Path(connection): Path<String>,
    CorrelationId(correlation): CorrelationId,
    headers: HeaderMap,
    Json(input): Json<StartFederationRequest>,
) -> Result<Response, ApiError> {
    let flow = state.federation.as_ref().ok_or(Error::NotFound)?;
    let actor = current_actor(&state, &headers, correlation).await?;
    let browser = cookie(&headers, "__Host-federation")
        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap_or_else(|| state.secrets.token());
    let url = flow
        .start(
            &connection,
            input.organization_id.map(Into::into),
            input.purpose.into(),
            actor.as_ref(),
            &browser,
        )
        .await?;
    Ok((
        [(
            header::SET_COOKIE,
            federation_cookie("__Host-federation", browser).to_string(),
        )],
        Json(AuthorizationRedirect { url }),
    )
        .into_response())
}

// Hash of the exact script in pages/federation.html. No provider content is interpolated.
const LANDING_CSP: &str = "default-src 'none'; script-src 'sha256-ZX1QWfJygnwnlrk2yJCo9xcEMvyXX4MKVPZSOrCvK08='; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";
#[utoipa::path(get,path="/v1/auth/federation/{connection}/callback",params(("connection"=String,Path)),responses((status=200,description="Inert landing response; browser removes the query before its CSRF-protected POST",body=String,content_type="text/html"),(status="default",description="Request failed",body=ErrorBody)))]
pub(crate) async fn federation_landing(Extract(state): Extract<State>) -> Response {
    (
        [
            (
                header::SET_COOKIE,
                csrf_cookie(state.secrets.token()).to_string(),
            ),
            (header::CONTENT_SECURITY_POLICY, LANDING_CSP.to_owned()),
        ],
        Html(include_str!("pages/federation.html")),
    )
        .into_response()
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ProviderCallback {
    state: String,
    code: Option<String>,
}
#[derive(Serialize, ToSchema)]
pub struct FederationDestination {
    destination: String,
}

#[utoipa::path(post,path="/v1/auth/federation/{connection}/callback",params(("connection"=String,Path),("Origin"=String,Header),("x-csrf-token"=String,Header)),request_body=ProviderCallback,responses((status=200,description="Server-selected local destination",body=FederationDestination),(status="default",description="Attempt could not be completed; start again",body=ErrorBody)))]
pub(crate) async fn finish_federation(
    Extract(state): Extract<State>,
    Path(connection): Path<String>,
    CorrelationId(correlation): CorrelationId,
    axum::Extension(source): axum::Extension<std::net::IpAddr>,
    headers: HeaderMap,
    Json(input): Json<ProviderCallback>,
) -> Result<Response, ApiError> {
    let flow = state.federation.as_ref().ok_or(Error::NotFound)?;
    if !flow
        .providers
        .connections()
        .iter()
        .any(|c| c.id == connection)
    {
        return Err(Error::NotFound.into());
    }
    let browser = cookie(&headers, "__Host-federation").ok_or(Error::Unauthenticated)?;
    let actor = current_actor(&state, &headers, correlation).await?;
    let device_label = crate::session_details::device_label(&headers);
    let country = state
        .session_countries
        .as_ref()
        .and_then(|lookup| lookup.country_code(source));
    let result = flow
        .finish(Callback {
            connection: &connection,
            state: &input.state,
            browser: &browser,
            code: input.code.as_deref(),
            actor: actor.as_ref(),
            correlation,
            details: SignInDetails {
                device_label: &device_label,
                country_code: country.as_deref(),
            },
        })
        .await;
    tracing::info!(operation="federation.callback", %connection, %correlation, outcome=if result.is_ok(){"accepted"}else{"rejected"});
    let completion = result?;
    let mut cookies = HeaderMap::new();
    let destination = match completion.outcome {
        FederationOutcome::Issued(_) => {
            set_cookie(&mut cookies, &session_cookie(completion.session_token))?;
            completion
                .organization
                .map_or_else(|| "/".to_owned(), |org| format!("/organizations/{org}"))
        }
        FederationOutcome::Pending(id) => {
            set_cookie(
                &mut cookies,
                &federation_cookie("__Host-federation-pending", id.to_string()),
            )?;
            set_cookie(
                &mut cookies,
                &federation_cookie("__Host-federation", browser),
            )?;
            "/?federation=pending".to_owned()
        }
        FederationOutcome::Linked => "/account/settings".to_owned(),
        FederationOutcome::Unlocked => {
            let org = completion.organization.ok_or(Error::Unavailable)?;
            match completion.purpose {
                Purpose::Test => format!("/organizations/{org}/settings"),
                Purpose::Enroll => "/invites".to_owned(),
                _ => format!("/organizations/{org}"),
            }
        }
    };
    Ok((cookies, Json(FederationDestination { destination })).into_response())
}
fn set_cookie(headers: &mut HeaderMap, cookie: &cookie::Cookie<'_>) -> Result<(), Error> {
    headers.append(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie.to_string()).map_err(|_| Error::Unavailable)?,
    );
    Ok(())
}
