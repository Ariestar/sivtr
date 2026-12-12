# Cloud, teams, and server-side search

Status: accepted, 2026-12-12. Supersedes the implicit "cloud-first" direction in
`PRODUCT.md` with concrete decisions so the web and sync work can proceed.

The cloud is the authoritative store for session history; the local archive is a
rebuildable cache. Teams are an access model over that store, not a second copy
of it. The service performs server-side decryption to power search, previews,
and thumbnails; the product must say so plainly and must not claim zero
knowledge.

- **Authority and conflicts.** The catalog is authoritative. Local archives pull
  catalog generations and revisions; a stale local copy is refreshed, not
  merged. A cataloged session with local events the catalog does not have yet is
  a local-difference conflict: pull records the conflict and skips the copy, so
  those events survive, and the device uploads them before the next refresh.
  Refresh never overwrites unuploaded local events. Local-only sessions are
  uploaded before they participate in a team scope. Conflicts resolve on the
  catalog side with revision numbers, never by last-writer-wins on the
  filesystem.
- **Keys.** One managed library key per account, wrapped by a server-held KEK.
  The server decrypts content objects for indexing and presentation. Device
  identities and transport encryption keep their existing role; they are not the
  data-at-rest boundary. Users can export the library key to leave; leaving
  revokes the server's wrapped copy.
- **Accounts and devices.** Sign-in is delegated to a hosted OIDC provider; no
  passwords are stored. The existing peer-share invite grants share access but
  does not issue a device identity. A device creates its local identity key
  before redemption; enrollment reuses the invite transport and redemption step,
  then adds an account-binding step: the server records the device public key
  under the signed-in account and returns a device grant. Removing a device
  revokes that grant and invalidates its daemon token on the next sync.
- **Teams and spaces.** A team is a named share scope over selected workspace
  catalogs. Membership is a capability grant; roles are `owner` and `member`.
  The owner's roster is the source of truth, mirroring the current group model.
  There is no separate team database and no team-only session copy; a member
  reads the owner's catalog through a capability.
- **Server-side search.** The service indexes decrypted catalog content with the
  same typed record model as the CLI. Search returns refs scoped by capability.
  Local BM25/structured search remains the offline path and does not depend on
  the service.
- **Attachments.** Content objects include attachment blobs. A capability may
  set `include_attachments`; the default is off because images are the highest
  privacy risk. Thumbnails are derived objects with their own retention.
- **Retention and offboarding.** Retention is per space. Offboarding revokes
  capabilities, deletes derived indexes and thumbnails, and leaves the owner's
  library intact. Account deletion removes wrapped keys and all derived objects.
- **Local encryption at rest.** Out of scope here; tracked separately. The local
  archive stays plaintext until that decision lands.

## Consequences

- A hosted service is required for accounts, teams, and server-side search; the
  CLI and daemon stay usable offline and without an account.
- The service is trusted with plaintext during indexing and presentation. This
  is a deliberate product trade-off, not an implementation shortcut.
- Capability scopes remain the one sharing primitive; team membership reuses
  grants instead of inventing a parallel permission system.

## Rejected alternatives

- **Zero-knowledge / E2E search.** Server-side ranking and thumbnails are not
  possible without plaintext; the product would lose its main web advantage.
- **A team server per team.** Duplicates catalogs, keys, and conflict handling
  before the scale justifies it.
- **Local-only teams.** Requires every member's machine to be online and turns
  the daemon into a distributed server. The existing share/grant/mount model
  already covers synchronous peer reads.
