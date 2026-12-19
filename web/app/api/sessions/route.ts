import { handleSessionsGet } from "@/lib/sessions-route";

export async function GET(request: Request) {
  return handleSessionsGet(request);
}
