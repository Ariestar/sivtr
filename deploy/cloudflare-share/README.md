# Cloudflare share host

`sivtr-share` stores encrypted hosted share bundles in R2, decrypts them with
the service recipient key, and renders read-only session pages. The public URL
is `https://sivtr.pages.dev/s/<capability>` through the Pages Function in
`docs-site/functions/s/[id].js`, which proxies to this Worker.

## Prerequisites

- A Cloudflare R2 bucket named `sivtr-shares`.
- A 32-byte base64url recipient secret in the Worker secret
  `SHARE_RECIPIENT_KEY`. The matching public key is served from `/api/key` and
  is used by `sivtr share create` for the default hosted mode.
- Bun for installs and script execution; Wrangler runs through `bunx`.

## Deploy

```bash
cd deploy/cloudflare-share
bun install
bunx wrangler r2 bucket create sivtr-shares
bunx wrangler deploy
bunx wrangler secret put SHARE_RECIPIENT_KEY
```

Deploy the docs site so the Pages Functions ship:

```bash
cd ../..
cd docs-site && bun run build
bunx wrangler pages deploy dist --project-name=sivtr --branch main
```

## Verify

```bash
curl --fail --show-error https://sivtr.pages.dev/s/<capability-id>
```

The response must be HTTP 200 with a valid certificate chain and contain the
shared session text.
