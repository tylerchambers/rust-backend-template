# Rust SaaS backend template

A Rust backend starter for applications where users belong to organizations and
share projects. It includes a JSON API, a background worker and a React workspace.

The example application supports:

- Passwordless email sign-in, verified email changes, session management and account deletion.
- Organizations with self-service membership, email invitations and one admin flag per membership.
- Searching, renaming, archiving and restoring projects, with version checks to prevent lost updates.
- Provider-neutral CAPTCHA (reCAPTCHA, hCaptcha or a local simulation) on sign-in, email-change and invitation requests. See [CAPTCHA](docs/captcha.md).
- Tenant isolation through PostgreSQL row-level security, plus audit records for identity and membership changes.
- Background invitation delivery, project indexing and identity cleanup through River.
- A separate [Administration portal](docs/operations.md#platform-operators) for installation-wide support and audit. Organization admins do not have operator access.

The stack is Axum, SQLx and PostgreSQL, with optional Redis caching and rate
limiting. [OpenAPI](openapi.json) and a [typed TypeScript client](sdk/src/index.ts)
are included. The Rust workspace separates domain logic, application services,
infrastructure and HTTP handlers.

## Quick start

Install [just](https://just.systems/), [Caddy 2](https://caddyserver.com/), rustup,
the exact Bun version in [`.bun-version`](.bun-version), and Docker with Compose v2. From the checkout,
`rustup toolchain install` installs the compiler, rustfmt and Clippy specified in
[`rust-toolchain.toml`](rust-toolchain.toml). Start Docker, then run:

```sh
just dev
```

This starts PostgreSQL and Mailpit, runs migrations, builds both browser apps and
starts the API, worker and Caddy. Open [Project desk](http://localhost:58039/) and
enter your email, select the simulated **I’m not a robot** check and choose **Send sign-in email**. Find the message at
<http://localhost:58029>. Open the link to sign in, or
choose **Enter a code** in Project desk and enter the six-digit code instead.
A new account starts with no organizations. Choose **New organization** above
the table to create one. **View archived** appears when you have archived organizations.

For the sample organizations, run `just seed` before first signing in as
`owner@example.test`. The seed is optional; startup never overwrites project edits.
Ctrl-C stops Caddy, the API and the worker. `just down` stops PostgreSQL and Mailpit
without deleting the database.

Every member can create, rename, and archive projects. Type in **Filter projects**
beside the Projects heading to search by name. Press Escape or choose **Clear filter**
to show all projects again. **View archived** appears when the organization has
archived projects. Restore a project to make it active again; there is no project delete action.
The breadcrumb trail above the page title links to each parent. From an invitation,
choose **Settings** to return to members or the organization name to return to projects.

Choose the **Organization settings** cog beside the organization name to see its members or leave.
Admins can rename or archive the organization, manage members, or choose
**Invite member**. Archiving keeps projects and memberships. An admin can
restore the organization from the archived list. Each organization must keep
an active admin. An invitation email lets the recipient sign in with its link
or code. Signing in does not join the organization. Select the invitation in
Notifications, or open **Invites** in your profile menu, to accept or decline.
After you respond, the notification moves to **Dismissed** and shows your decision.

Open your profile menu in the header to log out. **Account settings** lets you
change your sign-in address, review devices, or delete your account. Under
**Appearance**, turn **Dark mode** on or off for this browser. Account deletion
lists organizations where you're the only active admin. Transfer admin access
in Settings, or delete the organization if you're its only member. Request
one email change at a time. In the browser where you requested the change,
open the link sent to the new address or enter the six-digit code in Account
settings. Both expire after ten minutes. You stay signed in on all your
devices. To sign out a device, go to **Sessions** in Account settings.
Use `localhost` consistently: the frontend and [API](http://localhost:58039/openapi.json)
share the origin and cookies. Development email stays in the capture service.

Open [Administration](http://admin.localhost:58039/) to sign in as a platform
operator. [Provision the first operator](docs/operations.md#platform-operators)
before requesting a code; the sample seed does not create one. The portal has
its own hostname and cookies. You can use both apps in the same browser without
signing out of either one.

## Development

With `just dev` running, use `just frontend` in a second terminal to rebuild
both apps on save. Refresh to see changes; neither Rust process restarts.
Caddy serves both bundles and proxies API requests to `127.0.0.1:58040`.
`just frontend-bundle <directory>` builds Project desk; `just admin-bundle <directory>`
builds Administration. Neither needs the backend.

Run `just check` for the container-free checks. Run `just integration` for the
database, worker and browser tests with disposable services. `just --list`
shows all recipes.

See [Contributing](CONTRIBUTING.md) for testing and contract changes,
[architecture](docs/adr-001.md) for module boundaries and
[operations](docs/operations.md) for deployment.

## License

[MIT](LICENSE) © 2026 Tyler Chambers.
