# Federated identity and session provenance

The [provider kit](provider-kit.md) produces a verified namespace and subject. Only the [local federation workflow](../crates/application/src/federation.rs) can turn that result into a link, session or organization proof. A provider email never participates in that decision.

| Record | What it binds | Invalidation |
| --- | --- | --- |
| `federation_connections` | An immutable connection ID to its namespace and audience | Removing a registration from startup configuration does not make the ID available for reuse. |
| `federation_attempts` | One state digest to its browser, connection, purpose, and initiating session if present | A matching callback deletes the row before any exchange. Expiry is ten minutes; a failed exchange needs a new attempt. |
| `pending_federation_links`, `federation_mailbox_intents` | A verified external subject and a specific mailbox challenge to the initiating browser | Expiry, completion or a different browser/session prevents linking. Ordinary mailbox sign-in still works. |
| `public_identity_links` | One `(namespace, subject)` to a local user | Disconnect retires sessions issued via this link. Mailbox rename preserves the link; erasing the account removes it. |
| `work_bindings`, `session_work_proofs` | A workforce subject to one member/connection, and its proof to one session and organization | Member removal invalidates proofs. Resetting a binding also removes its proofs. Proof expires within eight hours and never extends the session. |
| `organization_sso_policies` | The work connection required to enter one organization | Reads and writes consult the current policy. A tested replacement must be explicitly enabled. Operator recovery is an audited disable, not a customer login. |

`sessions.public_link_id` and `sessions.work_organization_id` are historical provenance. Neither is cleared to turn a provider session into a mailbox session. An ordinary account session may unlock multiple organizations separately. A work-issued session remains tenant-restricted even after enforcement is disabled.

The [storage adapter](../crates/infrastructure/src/postgres/federation) owns transaction-time authority checks, uniqueness, issuance, and auditing. No transaction spans a request to an identity provider. Tenant policy, bindings and proofs use PostgreSQL row-level security. See [integration qualification](federation-integration.md) for the local fixture and checks.
