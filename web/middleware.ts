import { NextResponse, type NextRequest } from "next/server";

const COOKIE = "sivtr_token";

type TenantMap = { entries: Record<string, string>; invalid: boolean };

function tenants(): TenantMap {
  const raw = process.env.SIVTR_WEB_TENANTS;
  if (raw === undefined || raw.trim() === "") {
    return { entries: {}, invalid: false };
  }
  try {
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return { entries: {}, invalid: true };
    }
    const pairs = Object.entries(parsed);
    if (pairs.length === 0) {
      return { entries: {}, invalid: true };
    }
    if (pairs.some(([, value]) => typeof value !== "string" || value.trim() === "")) {
      return { entries: {}, invalid: true };
    }
    return {
      entries: Object.fromEntries(pairs as [string, string][]),
      invalid: false,
    };
  } catch {
    return { entries: {}, invalid: true };
  }
}

export function middleware(request: NextRequest) {
  const { entries, invalid } = tenants();
  if (invalid) {
    return new NextResponse("invalid SIVTR_WEB_TENANTS configuration", { status: 500 });
  }
  const queryToken = request.nextUrl.searchParams.get("token");
  const headerToken = request.headers.get("authorization")?.replace(/^Bearer\s+/i, "");
  const cookieToken = request.cookies.get(COOKIE)?.value;
  const token = queryToken ?? headerToken ?? cookieToken ?? "";
  const scopedHome = Object.prototype.hasOwnProperty.call(entries, token) ? entries[token] : undefined;

  if (Object.keys(entries).length > 0 && !scopedHome) {
    return new NextResponse("unauthorized", { status: 401 });
  }

  const headers = new Headers(request.headers);
  // Only server-configured tenant mappings may select a different Studio store.
  // The auth marker is likewise stripped from client input and set only after
  // a configured tenant token matches; restricted cloud bridges trust it.
  headers.delete("x-sivtr-home");
  headers.delete("x-sivtr-tenant-auth");
  if (scopedHome) {
    headers.set("x-sivtr-home", scopedHome);
    headers.set("x-sivtr-tenant-auth", "1");
  }
  const response = NextResponse.next({ request: { headers } });
  if (queryToken && scopedHome) {
    response.cookies.set(COOKIE, queryToken, {
      httpOnly: true,
      sameSite: "lax",
      path: "/",
    });
  }
  return response;
}

export const config = {
  matcher: ["/((?!_next/static|_next/image|favicon.ico).*)"],
};
