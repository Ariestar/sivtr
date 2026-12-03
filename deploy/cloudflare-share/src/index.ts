interface Env {
  SHARE_ORIGIN: string;
}

const HOP_BY_HOP = new Set([
  "connection",
  "keep-alive",
  "proxy-authenticate",
  "proxy-authorization",
  "te",
  "trailer",
  "transfer-encoding",
  "upgrade",
]);

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const origin = env.SHARE_ORIGIN?.replace(/\/+$/, "");
    if (!origin || !origin.startsWith("http")) {
      return new Response("SIVTR_SHARE_ORIGIN is not configured", { status: 503 });
    }
    const incoming = new URL(request.url);
    const method = request.method.toUpperCase();
    const isSharePage = /^\/s\/[A-Za-z0-9_-]+$/.test(incoming.pathname);
    const isAsset = incoming.pathname.startsWith("/_next/static/")
      || incoming.pathname === "/icon.svg"
      || incoming.pathname === "/favicon.ico";
    if ((method !== "GET" && method !== "HEAD") || !(isSharePage || isAsset)) {
      return new Response("Not found", { status: 404 });
    }
    const target = new URL(`${origin}${incoming.pathname}${incoming.search}`);
    const headers = new Headers(request.headers);
    for (const name of HOP_BY_HOP) headers.delete(name);
    headers.set("x-forwarded-host", incoming.host);
    headers.set("x-forwarded-proto", "https");
    const response = await fetch(new Request(target, {
      method: request.method,
      headers,
      body: request.method === "GET" || request.method === "HEAD" ? undefined : request.body,
      redirect: "manual",
    }));
    const out = new Headers(response.headers);
    for (const name of HOP_BY_HOP) out.delete(name);
    out.set("strict-transport-security", "max-age=31536000; includeSubDomains");
    out.set("x-content-type-options", "nosniff");
    out.set("x-robots-tag", "noindex, nofollow");
    out.set("referrer-policy", "no-referrer");
    return new Response(response.body, { status: response.status, headers: out });
  },
};
