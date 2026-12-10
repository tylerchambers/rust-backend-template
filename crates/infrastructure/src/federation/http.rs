//! A bounded, non-redirecting transport for discovery, exchange and account lookup.
use bytes::Bytes;
use domain::Error;
use huskarl::core::{
    Error as ProtocolError, RetryAdvice,
    http::{HttpClient, HttpResponse, Idempotency},
    platform::MaybeSendBoxFuture,
};
use reqwest::{Client, Request, Url};
use std::time::Duration;

pub(super) fn client() -> Result<Client, Error> {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::ACCEPT,
        reqwest::header::HeaderValue::from_static("application/json"),
    );
    Client::builder()
        .default_headers(headers)
        .user_agent("project-desk-federation")
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| Error::Unavailable)
}
#[derive(Clone)]
pub(super) struct Transport {
    pub client: Client,
    pub local_http: bool,
}
impl Transport {
    pub fn allows(&self, url: &Url) -> bool {
        super::config::endpoint(url, self.local_http)
    }
    pub async fn send(&self, request: Request) -> Result<HttpResponse, Error> {
        if !self.allows(request.url()) {
            return Err(Error::Invalid);
        }
        let mut response = self
            .client
            .execute(request)
            .await
            .map_err(|_| Error::Unavailable)?;
        let status = response.status();
        if status.is_redirection() || status.is_server_error() {
            return Err(Error::Unavailable);
        }
        let headers = response.headers().clone();
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Unavailable)? {
            if chunk.len() > 1_048_576 - body.len() {
                return Err(Error::Unavailable);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(HttpResponse {
            status,
            headers,
            body: body.into(),
        })
    }
}
impl HttpClient for Transport {
    fn execute(
        &self,
        request: ::http::Request<Bytes>,
        _: Idempotency,
    ) -> MaybeSendBoxFuture<'_, Result<HttpResponse, ProtocolError>> {
        Box::pin(async move {
            let request = request
                .try_into()
                .map_err(|_| ProtocolError::new(RetryAdvice::No, Error::Invalid))?;
            self.send(request)
                .await
                .map_err(|err| ProtocolError::new(RetryAdvice::No, err))
        })
    }
}
