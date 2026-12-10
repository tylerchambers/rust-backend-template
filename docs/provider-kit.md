# Customer sign-in provider kit

Set `FEDERATION_CONFIG` to the path of a deployment-owned TOML file, and supply each referenced secret in the server environment. With the variable unset, no connections are advertised and no provider is contacted. A malformed file, duplicate ID, missing secret, or GitHub connection with an organization audience is a startup error. A provider outage affects attempts through that connection rather than startup. The operator portal never uses this registry.

```toml
[[auth.connections]]
id = "google"
label = "Google"
protocol = "oidc"
issuer = "https://accounts.google.com"
client_id = "replace-with-your-google-client-id"
client_secret_env = "GOOGLE_CLIENT_SECRET"

[[auth.connections]]
id = "github"
label = "GitHub"
protocol = "github"
client_id = "replace-with-your-github-client-id"
client_secret_env = "GITHUB_CLIENT_SECRET"

[[auth.connections]]
id = "acme-work"
label = "Acme SSO"
organization_id = "79c4bc77-3915-49bd-9a10-f4ef084591b5"
protocol = "oidc"
issuer = "https://acme.example.test/oauth2/default"
client_id = "project-desk"
client_secret_env = "ACME_SSO_CLIENT_SECRET"
```

Copy only the connections you enable. Register the **exact** redirect URI for each with its provider: for `PUBLIC_ORIGIN=https://desk.example` and ID `acme-work`, it is `https://desk.example/v1/auth/federation/acme-work/callback`. IDs use 1–64 lowercase ASCII letters, digits, underscores or hyphens. Never reuse an ID for another issuer or organization; register a new ID and test it before changing policy. Omitting `organization_id` makes a **public** sign-in connection. Restrict workforce eligibility at the workforce issuer, not by matching email domains here.

## What runs

* `infrastructure::federation::Registry::load` reads settings synchronously. The resulting `application::federation_flow::Providers` supplies connection summaries, authorization URLs and verified subjects. Only deployment code controls issuers, scopes, endpoints, client credentials and redirect URIs. The application owns state, nonce, verifier, attempt claiming, browser binding and local authority. Do not log the authorization URL, callback query, credential or raw claims.
* **OIDC:** Huskarl discovers the exact issuer on begin and again on exchange. It fetches current signing keys for verification, so a new attempt can use rotated keys without a restart. It requests only `openid`, uses an authorization code with S256 PKCE, and validates the signed ID token against discovery, the client audience, expiry and the original nonce. The adapter checks the authorized party if supplied. Only advertised asymmetric signing algorithms are eligible; additional audiences are not trusted. The namespace is the exact configured issuer and the subject is `sub`. A returned username/name is an optional display hint, not a linking key. Email and access tokens never identify a local account.
* **GitHub:** The shared S256 flow uses Huskarl's authorization-code grant. The token is used only for `GET https://api.github.com/user`; no private-profile or mailbox scopes are requested. The numeric `id` is decoded as an unsigned integer and preserved as decimal text even above JavaScript's exact-integer range. A renamed `login` only changes the optional label. Namespace: `https://github.com`.
* The shared HTTP client verifies TLS, refuses redirects, disables exchange retries, and bounds request time and response bytes. HTTP is accepted only for a loopback provider in local HTTP-loopback development; deployed issuers require HTTPS. Treat configured issuers and their discovery documents as trusted infrastructure and constrain outbound network access at deployment. Tokens are not persisted and no refresh/offline scopes are requested. After a timeout or rejected exchange, start again; never replay the spent code.

## Adding a provider

A third OIDC issuer needs only another TOML record and registered redirect URI. For another OAuth provider with a bearer-authenticated JSON account endpoint, follow [`github.rs`](../crates/infrastructure/src/federation/github.rs): declare the fixed endpoints and minimum scopes, decode the immutable account ID plus optional display label, and register the adapter and its namespace in [`config.rs`](../crates/infrastructure/src/federation/config.rs). The shared [`UserApi`](../crates/infrastructure/src/federation/oauth.rs) handles code exchange and authenticated fetching. Do not register a provider whose account API cannot establish a stable subject. No session, database or sign-in page changes belong in an adapter.

Run `cargo test --locked -p infrastructure --lib federation::`. The loopback fixtures exercise the production protocol clients without external accounts. Run the reusable `adapter_contract` against a new fixture: authenticated replies with renamed handles must map to the same namespace and subject; a reply without a stable ID must fail. The signed OIDC fixture covers a configured workforce issuer, PKCE, nonce, issuer/audience/authorized-party checks, expiration, signature failures and key rollover. These are protocol tests, not certification or live-provider qualification.