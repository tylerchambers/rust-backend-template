# CAPTCHA

CAPTCHA is one layer of abuse prevention. It runs alongside authentication,
authorization, CSRF, source admission budgets, durable per-mailbox and
per-organization budgets, and the optional Redis limiter. It replaces none of
them. It protects operations where one automated request makes us email
someone, and where the existing budgets limit volume without telling a script
from a person.

## Endpoint decisions

Audited against `crates/api/src/router.rs`, `operator_auth.rs` and `platform.rs`.
The API has no passwords. Sign-in, registration and account recovery all go
through `POST /v1/auth/request`, which emails a link and a six-digit code.

### Protected on every request

| Operation | Why |
| --- | --- |
| `POST /v1/auth/request` | **Registration, sign-in and recovery.** An unauthenticated caller can make us email any address. A new address gets a welcome email, so this endpoint also starts registration. Each request also issues a fresh code for the confirmation step. Budgets limit volume per mailbox and per source but cannot tell a script from a person, and a botnet gets past per-source limits. |
| `POST /v1/me/email/request` | **Email change.** Sends a link and code to an address the caller chooses, which may belong to someone else. A recent sign-in and one pending change per account limit this. Without CAPTCHA, a script holding many cheap accounts could still mail arbitrary addresses. |
| `POST /v1/organizations/{id}/invitations` | **Invitations.** Sends mail to a third party. Budgets per organization and per recipient exist, but one account can create any number of organizations. Invitation spam is a common way to abuse a SaaS product. |

There is no separate "resend" endpoint. Resending a sign-in email or an
invitation means calling one of these operations again, so the same check
applies.

### Conditional enforcement: considered, not used

The usual conditional design asks for a CAPTCHA only after repeated failed
logins. That protects password checks against credential stuffing. This API has
no password to stuff:

- `POST /v1/auth/confirm` accepts either an emailed 256-bit link token or a
  six-digit code. Each mailbox allows five code attempts (`auth_limits`), and
  every new code requires the CAPTCHA on `/v1/auth/request`. Each solved
  CAPTCHA is therefore worth at most five guesses, out of one million codes. A
  second CAPTCHA at confirmation would add friction to the emailed link and
  would not reduce that bound much.
- `POST /v1/me/email/confirm` accepts the link token or six-digit code sent
  to the new mailbox, only in the requesting session. Each account gets five
  confirmation attempts per fifteen minutes across both options.

Conditional enforcement needs failure signals, and the per-mailbox counters
already provide them. If a password or another long-lived guessable credential
is ever added, gate that confirmation on those counters.

### Unprotected

| Operation | Why |
| --- | --- |
| `POST /v1/auth/confirm`, `POST /v1/me/email/confirm` | See above. Attempt budgets bound guessing. The issuing step carries the CAPTCHA. |
| `POST /v1/admin/auth/request`, `POST /v1/admin/auth/confirm` | Mail goes only to mailboxes an operator already provisioned, so no third party can be targeted. The response never reveals whether a mailbox is provisioned, and source and mailbox budgets apply. Loading a vendor script would add third-party JavaScript to the privileged origin, and allowing `www.google.com` in its `script-src` weakens CSP (JSONP gadgets). The admin origin's CSP stays `'self'`. |
| `POST /v1/organizations`, projects, renames, archive and restore | Requires a session. Affects only the caller's own tenant. Limited by the per-source write budget. No external side effects. |
| Accepting or declining invitations, notifications, sessions, logout | Requires a session. Acts only on the caller's own records. |
| Membership role changes, removal, leaving, revoking invitations | Requires an admin or the member themself. Reduces access and sends no mail. |
| `DELETE /v1/me`, `DELETE /v1/me/deletion-blockers/{id}` | Destructive, but only to the caller's own data. A recent sign-in is required. |
| Every `/v1/admin/*` write | Operator-only, with a recorded reason and audit. |
| All `GET`s, including `/v1/auth/csrf` | No side effects beyond a CSRF cookie. |

Revisit this table when you add an endpoint that sends mail or other messages,
writes data without a session, or triggers expensive downstream work.

## Design

```text
browser form ── useCaptcha(action) ──▶ provider driver (recaptcha | hcaptcha | simulated)
     │ token in `x-captcha-token`
     ▼
api handler ── HumanVerification::verify(action, token, source) ──▶ dyn CaptchaVerifier
     │ CaptchaPass (only minted on success)                          ├ RecaptchaVerifier ─┐
     ▼                                                               ├ HcaptchaVerifier ──┴▶ SiteVerify (hyper, rustls, timeout)
application service (requires CaptchaPass for its action)            └ SimulatedVerifier (local)
```

- **Port.** `application::captcha` defines `CaptchaVerifier`, the operation
  enum `CaptchaAction`, and the outcomes `CaptchaRejection` (invalid, expired,
  replayed, hostname or action mismatch) and `CaptchaUnavailable`.
  In production builds, only `HumanVerification` can construct a `CaptchaPass`.
  Workflow tests get one from `CaptchaPass::for_tests`, which exists only with
  the `test-support` feature, and only dev-dependencies enable that feature.
- **Enforcement.** `Authentication::request`, `Authentication::request_email_change`
  and `Invitations::invite` take a `CaptchaPass` and check its action. A handler
  cannot skip verification and still compile, and a pass for one operation
  cannot be used for another. Handlers verify before they call the service, so
  no database transaction or lock stays open during the provider round trip.
  Verification happens before any mail is sent or row is written.
- **Composition.** `apps/server` reads `CAPTCHA_PROVIDER` and builds a single
  verifier. Nothing else names a vendor. `GET /v1/captcha` tells the browser
  which widget to render and gives it the public site key.
- **Frontend.** `apps/frontend` keeps vendor script loading, rendering, token
  expiry, errors and reset inside `infrastructure/captcha.ts` drivers. Forms use
  `useCaptcha(action)` and render `<CaptchaField>`. The form calls `reset()`
  after every submission, because the server consumes a token even when the
  operation then fails.

## Security properties

- **Fail closed.** A missing token, a rejected token, an unrecognized provider
  response, a timeout or a provider outage never yields a pass.
- **Errors.** A rejected challenge returns `400 {"code":"captcha_failed"}`. A
  provider outage or a misconfigured secret returns `503 {"code":"unavailable"}`.
  The response body never gives the reason. Server logs record the provider and
  a reason category (`captcha.rejected`, `captcha.unavailable`).
- **Never logged.** Tokens, secrets, request bodies and raw provider errors.
- **Expiry and replay.** Both providers accept a token once and expire it after
  about two minutes. The adapters also reject a `challenge_ts` more than three
  minutes old and treat `timeout-or-duplicate` / `already-seen-response` as
  expired or replayed. The simulated provider enforces the same two-minute
  lifetime and single use itself.
- **Hostname and action.** The adapters compare `hostname` with the host of
  `PUBLIC_ORIGIN`. hCaptcha also checks that the token belongs to our site key.
  reCAPTCHA v2 and hCaptcha do not bind tokens to an action, so `CaptchaPass`
  enforces the action on our side. The simulated provider binds the action into
  its token so tests exercise that path.
- **Bounded verification.** Connecting has a 3-second budget and the whole
  verification has 5 seconds. The client is HTTPS-only, uses WebPKI roots and
  pools connections. Each request is still bounded by the 15-second limit in
  the security middleware.
- **Production guard.** `CAPTCHA_PROVIDER=simulated` is accepted only with
  `ENVIRONMENT=development`, the same rule as `MAIL_MODE=capture`. Any other
  environment refuses to start. Starting also fails when the provider is
  missing or unknown, or when its keys are missing or malformed.

## Configuration

| Variable | Values |
| --- | --- |
| `CAPTCHA_PROVIDER` | `recaptcha`, `hcaptcha` or `simulated` (development only). Required. |
| `CAPTCHA_SITE_KEY` | Public site key. Required for `recaptcha` and `hcaptcha`. |
| `CAPTCHA_SECRET` | Server secret. Required for `recaptcha` and `hcaptcha`. Never sent to the browser. |
| `CAPTCHA_CSP_SOURCES` (edge) | Sources added to the customer site's `script-src`, `frame-src`, `style-src` and `connect-src`. reCAPTCHA: `https://www.google.com/recaptcha/ https://www.gstatic.com/recaptcha/ https://recaptcha.google.com/recaptcha/`. hCaptcha: `https://hcaptcha.com https://*.hcaptcha.com`. Leave empty for `simulated`. The admin site never gets these sources. |

reCAPTCHA means v2 with the checkbox widget. If you turn off the "Verify the
origin of reCAPTCHA solutions" setting in its admin console, the hostname check
here still applies. `just dev` and `just integration` set `simulated`. Tests
never contact a provider.
