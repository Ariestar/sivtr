import { Backend } from "sivtr-native";

async function parseResponse<T>(request: unknown): Promise<T> {
  const encoded = await Backend.request(JSON.stringify(request));
  try {
    return JSON.parse(encoded) as T;
  } catch {
    throw new Error("sivtr daemon returned invalid JSON");
  }
}

/**
 * Sends one local daemon request through the native bridge. The Rust side
 * resolves SIVTR_HOME, ensures the daemon is running on protocol 8, and
 * unwraps the daemon's response envelope before returning its inner JSON.
 */
export function daemonRequest<T>(request: unknown): Promise<T> {
  return parseResponse<T>(request);
}

/**
 * Sends a Session Studio operation. Callers must pass an explicitly built,
 * allowlisted request, never a raw client body.
 */
export function studioRequest<T>(request: Record<string, unknown>): Promise<T> {
  return daemonRequest<T>({ Studio: { request } });
}

/**
 * Sends one restricted Studio cloud-drive/organization-sync bridge request.
 */
export function studioCloudRequest<T>(request: Record<string, unknown>): Promise<T> {
  return daemonRequest<T>({ StudioCloud: { request } });
}

/**
 * Sends one Thread model operation over the daemon's Thread request envelope.
 */
export function threadRequest<T>(request: Record<string, unknown>): Promise<T> {
  return daemonRequest<T>({ Thread: { request } });
}
