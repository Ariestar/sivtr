import { NextResponse, type NextRequest } from "next/server";

const COOKIE = "sivtr_token";

function tenants(): Record<string, string> {
  const raw = process.env.SIVTR_WEB_TENANTS;
  if (!raw) return {};
  try {
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return {};
    return Object.fromEntries(
      Object.entries(parsed).filter(
        (entry): entry is [string, string] =>
          typeof entry[0] === "string" && typeof entry[1] === "string",
      ),
    );
  } catch {
    return {};
  }
}

export function middleware(request: NextRequest) {
  const map = tenants();
  const queryToken = request.nextUrl.searchParams.get("token");
  const headerToken = request.headers.get("authorization")?.replace(/^Bearer\s+/i, "");
  const cookieToken = request.cookies.get(COOKIE)?.value;
  const token = queryToken ?? headerToken ?? cookieToken ?? "";
  const scopedHome = map[token];

  if (Object.keys(map).length > 0 && !scopedHome) {
    return new NextResponse("unauthorized", { status: 401 });
  }

  const headers = new Headers(request.headers);
  if (scopedHome) headers.set("x-sivtr-home", scopedHome);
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
