import { handleStudioCloudPost } from "@/lib/studio-cloud-route";

/**
 * Restricted Studio cloud-drive and organization-sync endpoint. Request
 * validation, confirmation, and the fixed operation allowlist live in
 * `lib/studio-cloud-route.ts` so contract tests can inject a requester without
 * replacing the real daemon module.
 */
export async function POST(request: Request) {
  return handleStudioCloudPost(request);
}
