use super::oauth::UserApi;
use crate::InfraResult;
use domain::Error;
use reqwest::Url;
use serde::Deserialize;

pub(super) const NAMESPACE: &str = "https://github.com";

pub(super) fn adapter() -> InfraResult<UserApi> {
    Ok(UserApi {
        authorize: Url::parse("https://github.com/login/oauth/authorize")?,
        token: Url::parse("https://github.com/login/oauth/access_token")?,
        account: Url::parse("https://api.github.com/user")?,
        // GET /user returns the numeric ID without any private-account or email scope.
        scopes: &[],
        identity,
    })
}

fn identity(body: &[u8]) -> Result<(String, Option<String>), Error> {
    #[derive(Deserialize)]
    struct GithubUser {
        id: u64,
        login: Option<String>,
    }
    let user: GithubUser = serde_json::from_slice(body).map_err(|_| Error::Unauthenticated)?;
    if user.id == 0 {
        return Err(Error::Unauthenticated);
    }
    Ok((user.id.to_string(), user.login))
}
