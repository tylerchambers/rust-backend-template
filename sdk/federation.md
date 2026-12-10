# Browser federation integration

The browser uses only registered connection IDs and server-selected destinations. All writes use the host's existing Origin, double-submit CSRF token and cookies; redirects are disallowed on the fetch itself. The provider authorization URL is opened by top-level navigation after a successful POST. The operator host never participates in customer federation.

| Method and route | Request JSON | Success |
| --- | --- | --- |
| GET `/v1/auth/connections` | — | `[{id,label}]` (public only) |
| GET `/v1/organizations/{organization}/sso` | — | `{connections:[{id,label}],required:string\|null}` (organization only; also discoverable from its signed-out entry link) |
| POST `/v1/auth/federation/{connection}/start` | `{purpose,organization_id?}` | `{url}` (HTTPS authorization URL); `purpose` is `sign_in`, `link`, `enroll`, `unlock` or `test` |
| POST `/v1/auth/federation/mailbox` | `{purpose,email,connection_id?}`; `pending` needs only the browser cookie; `link`, `disconnect`, `enroll`, `test` require the registered connection ID | 202; use the existing mailbox confirmation endpoint, then explicitly resume the selected action |
| GET `/v1/account/sign-in-methods` | — | `{email,linked:[{id,label}]}` |
| POST `/v1/account/sign-in-methods/{connection}/disconnect` | none | 204 |
| GET `/v1/auth/federation/pending` | — | `{connection:{id,label},account_label:string\|null}` or 204 when absent/expired |
| POST `/v1/auth/federation/pending` | none | 204; confirm in current authenticated browser |
| POST `/v1/organizations/{organization}/sso/require` | `{connection_id}` | 204 |
| POST `/v1/organizations/{organization}/sso/disable` | none | 204 |
| POST `/v1/organizations/{organization}/sso/reset` | `{connection_id,user_id}` | 204 |
| POST `/v1/admin/organizations/{organization}/sso/recover` | `{reason}` | 204 (operator only) |

The organization-specific browser link is `/organizations/{uuid}/sso`. The server may return pending users to `/?federation=pending` for mailbox verification. Once signed in, the customer shell checks pending proof even if a mailbox link returns the browser to `/`. No confirmation occurs on GET. Return enrolled invitees to `/invites` for explicit acceptance, tested admins to `/organizations/{uuid}/settings`, and unlocked members to `/organizations/{uuid}`. Callback landing and finalization are server-owned.
`beginFederation(client, header, connection, intent)` and `requestFederationMailbox(client, header, email, intent)` are exported by `rust-backend-template-sdk`. They return the typed SDK result; check `response.status` before consuming it. For browser navigation, validate the HTTPS authorization URL. `GET /v1/organizations` and `GET /v1/me/invitations` return a per-session `work_sso_required` flag; refresh these lists after proof, and never treat the flag as authority for a workspace request. The mailbox-only step-up link is `/?federation=account` and does not accept a redirect URI.
