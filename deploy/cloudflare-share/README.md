# Cloudflare share host

`sivtr-share` terminates TLS at Cloudflare and forwards the read-only
`/s/<capability>` route to the sivtr web origin. The public URL is served from
`https://sivtr.pages.dev/s/<capability>` through the Pages Function in
`docs-site/functions/s/[id].js`, which proxies to this Worker.

## Prerequisites

- The web origin must be reachable over HTTPS and run the sivtr web app with
  `SIVTR_SHARE_BASE_URL=https://sivtr.pages.dev`.
- `sivtr.pages.dev` serves the Pages project; the `/s/*` Function proxies to
  this Worker. No custom DNS record is required for the share host.

## Deploy

```bash
cd deploy/cloudflare-share
wrangler deploy
wrangler secret put SHARE_ORIGIN   # https://origin.example.com
```

Deploy the docs site so the Pages Function ships:

```bash
cd docs-site && bun run build
wrangler pages deploy dist --project-name=sivtr --branch main
```

## Verify

```bash
curl --fail --show-error https://sivtr.pages.dev/s/<capability-id>
```

The response must be HTTP 200 with a valid certificate chain and contain the
shared session text.
