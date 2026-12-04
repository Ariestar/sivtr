const SHARE_ORIGIN = "https://sivtr-share.wolllf.workers.dev";

export async function onRequest({ request, params }) {
  const path = "/api/" + (params.path ?? []).join("/");
  if (!/^\/api\/(?:key|shares(?:\/[^/]+)?)$/.test(path)) {
    return new Response("Not found", { status: 404 });
  }
  const headers = new Headers();
  for (const name of ["content-type", "accept", "authorization", "user-agent"]) {
    const value = request.headers.get(name);
    if (value) headers.set(name, value);
  }
  const response = await fetch(`${SHARE_ORIGIN}${path}`, {
    method: request.method,
    headers,
    body: request.method === "GET" || request.method === "HEAD" ? undefined : request.body,
  });
  const out = new Headers(response.headers);
  out.set("cache-control", "no-store");
  return new Response(response.body, { status: response.status, headers: out });
}
