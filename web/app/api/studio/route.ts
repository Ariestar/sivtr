import { handleStudioPost } from "@/lib/studio-route";

/**
 * Session Studio endpoint. The request validation, allowlist, and daemon
 * projection live in `lib/studio-route.ts` so contract tests can inject a
 * requester without replacing the real daemon module.
 */
export async function POST(request: Request) {
  return handleStudioPost(request);
}
