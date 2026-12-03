# Cloudflare share host

`sivtr-share` terminates TLS at Cloudflare and forwards `share.hnnulwh.cn`
to the sivtr web origin that serves the read-only `/s/<capability>` route.

## Prerequisites

- The `hnnulwh.cn` zone must be active in the same Cloudflare account as the
  Worker. Custom hostnames cannot be attached to a zone owned by another
  account.
- The web origin must be reachable over HTTPS and run the sivtr web app with
  `SIVTR_SHARE_BASE_URL` pointing at the public share host.

## Deploy

```bash
cd deploy/cloudflare-share
wrangler deploy
wrangler secret put SHARE_ORIGIN   # https://origin.example.com
```

Then attach the custom domain from the Cloudflare dashboard (Workers →
sivtr-share → Settings → Domains & Routes) or with a `routes` entry in
`wrangler.toml` once the zone is active.

## Verify

```bash
curl --fail --show-error https://share.hnnulwh.cn/s/<capability-id>
```

The response must be HTTP 200 with a valid certificate chain and contain the
shared session text.
