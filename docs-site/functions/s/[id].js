const SHARE_ORIGIN = "https://sivtr-share.wolllf.workers.dev";

export async function onRequest({ params, request }) {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("Not found", { status: 404 });
  }
  const id = String(params.id || "");
  if (!/^[A-Za-z0-9_-]+$/.test(id)) {
    return new Response("Not found", { status: 404 });
  }
  const upstream = await fetch(`${SHARE_ORIGIN}/s/${encodeURIComponent(id)}`, {
    method: request.method,
    headers: {
      accept: request.headers.get("accept") || "text/html",
      "user-agent": request.headers.get("user-agent") || "sivtr-pages-share",
    },
  });
  const headers = new Headers(upstream.headers);
  headers.set("x-robots-tag", "noindex, nofollow");
  headers.set("referrer-policy", "no-referrer");
  return new Response(upstream.body, { status: upstream.status, headers });
}
