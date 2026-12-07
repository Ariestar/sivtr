---
title: Share session history
description: Grant scoped read access to cloud sessions through capabilities and read-only web links.
---

Sivtr shares cloud sessions through capabilities. A capability names a scope (`all`, one session, one provider, or a record-level selection), an expiry, and the recipient device allowed to read it. The web app and the CLI use the same capability model.

## Create a hosted share

Hosted sharing reads the local archive and uploads an encrypted bundle to the sivtr share service. It does not need cloud sync, a recipient device, or a personal R2 bucket:

```bash
sivtr share create --scope session:<session-id> --expires 7d
```

`--scope` accepts `all`, `session:<id>`, or `provider:<name>`. For `session:<id>`, the short display id shown in the TUI is accepted when it matches exactly one archived session. `--expires` accepts `2h`, `1d`, `3d`, `7d`, or `30d`. On success the CLI prints the capability id and the read-only web link:

```text
capability created: cap-xxxxxxxxxxxx
url: https://sivtr.pages.dev/s/cap-web-xxxxxxxxxxxx
```

Set `SIVTR_SHARE_BASE_URL` to the public share host when running the CLI. The web app renders the share origin from the same setting.

The **Shares** page creates hosted links without a recipient device and lists every local share from `shares.json`, including hosted links created by the CLI or TUI. Revoking a hosted link deletes the remote object; device capabilities also disappear from the recipient on the next fetch.

The link renders the scoped conversation with the same conversation view and design tokens as the web session page. Viewers install nothing and sign in nowhere. The share host decrypts the capability server-side with its managed key; do not put secrets in sessions you share.

## Share selected dialogues

In the TUI, mark dialogues or content blocks with `Space` (or mark a range with `v`) and press `s`. Marks can span several sessions; one link carries exactly those records, and unselected records from the same sessions stay out of the payload. Without marks, `s` shares the whole focused session. CLI scopes and TUI marks are normalized into the same record-level selection before upload, so equivalent selections produce the same conversation.

The public page groups records into the web conversation cards, with part labels for user, assistant, thinking, skill, tool, result, shell, and error, and the same light/dark surface, rule, text, and mono tokens as the session page in the web app.

Cloud sync writes zstd-compressed catalogs and chunks. All devices that share a remote must run the same release: a mixed-version device cannot read a remote after another device has published with the new format. Existing settings stay read-only for push until you run `sivtr sync upgrade --yes`; do that only after every device is upgraded.

Rollout for an existing remote:

1. On every device, set `[capture] cloud_push = false` and restart the daemon.
2. Upgrade every device to this release.
3. Run `sivtr sync upgrade --yes` on each device.
4. Set `cloud_push = true` again and restart the daemon.

## Live refresh

A share created from `--scope` or `--refs` saves that selection. The daemon rebuilds it after each capture pass, and `sivtr share refresh [id]` rebuilds one share (or every live share) on demand. A refresh that produces the same selection is skipped.

- Hosted links keep the same URL and revoke token; the browser shows the new bundle on reload.
- Device capabilities keep the same id and bump their revision; recipient snapshots update on the next `share attach`.
- An expired or revoked share is not refreshed.
- Links created before live refresh have no saved selection and stay frozen.

## Device sharing

Cloud sync and a registered recipient remain available for device-to-device import:

```bash
sivtr sync init --remote s3://bucket/prefix
sivtr sync now
sivtr share register --device my-laptop
sivtr share create --scope session:<session-id> --to my-laptop --expires 7d
```

A recipient device with the matching private key can hydrate the scoped sessions into its own archive:

```bash
sivtr share attach cap-xxxxxxxxxxxx
```

Attached sessions are read-only copies. Later revocation by the owner stops the web link; previously attached local copies remain in the recipient archive.

## Peer workspace sharing

A peer share needs no bucket and no hosted service. The owner's daemon serves live, read-only queries from one workspace:

```bash
sivtr share create --to peer --expires 1d       # stdout is the single-use invite key
sivtr share accept --as desk <invite>         # on the peer, in the target workspace
sivtr s desk:terminal --latest 5       # query through the mount
```

`share create --to peer` creates or reuses the daemon share for the current workspace and prints the bare invite key on stdout. The owner must keep the daemon running while peers query; `sivtr share grants` lists peer access and `sivtr share revoke --peer <peer>` withdraws it. Peer shares are not uploaded anywhere and do not require cloud sync.

## Revoke

```bash
sivtr share revoke cap-xxxxxxxxxxxx
```

Revocation deletes the capability object from the remote. Unknown, revoked, and expired capabilities return a rejection page with no session content.

## Web UI

The **Shares** page lists outgoing and incoming capabilities and lets you revoke them. The web session **Create** action defaults to a hosted web link; choose **Device capability** there to use the `--to` flow. Hosted links can also be created with the TUI `s` shortcut or `sivtr share create`. The TUI shortcut fixes a seven-day expiry; `sivtr share create` accepts `--expires` or creates a link without an expiry. The web Shares page disables **Revoke** for expired records, while `sivtr share revoke` can still delete an expired hosted link.

## Safety defaults

- Access is read-only.
- Every capability has an explicit scope and optional expiry.
- Revocation takes effect immediately for the web view.
- The share host uses a managed key and performs server-side decryption; treat share links as bearer credentials until they expire or are revoked.
- Local archive copies received through `share attach` stay local and are not updated after revocation.

## Command map

| Command | Purpose |
| --- | --- |
| `sivtr share register --device <name>` | Register this device's public key on the remote |
| `sivtr share create --scope <scope> [--to <device>] [--expires <ttl>]` | Hosted link by default; device capability with `--to` |
| `sivtr share attach <capability-id>` | Import the scoped sessions into this archive |
| `sivtr share accept <url\|capability-id\|invite>` | Accept any received share; use `--as <alias>` for a peer invite |
| `sivtr share refresh [<capability-id>]` | Rebuild live shares from the local archive |
| `sivtr share revoke <capability-id>` | Delete the capability and stop the link |
| `sivtr share create --to peer` | Create/reuse this workspace's peer share and print an invite |
| `sivtr share accept --as <alias> <invite>` | Mount a peer workspace share (no bucket or hosted service) |
| `sivtr sync now` | Push local sessions and refresh the cloud catalog |

Exact syntax: [CLI Reference](/reference/cli/).

## Multi-tenant web

The local web app can serve several isolated homes from one deployment. Set
`SIVTR_WEB_TENANTS` to a JSON object mapping opaque tokens to `SIVTR_HOME`
paths:

```bash
SIVTR_WEB_TENANTS='{"token-a":"/srv/sivtr/alice","token-b":"/srv/sivtr/bob"}' bun run start
```

The middleware rejects requests without a known token, scopes every daemon
request to that tenant's home, and starts a daemon with that `SIVTR_HOME`.
Open `/?token=<token>` once to store the token in an HTTP-only cookie. With no
`SIVTR_WEB_TENANTS`, the app keeps the single-user local behavior.
