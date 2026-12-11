/**
 * Go live's status, for what must not interrupt a broadcast (state/update.ts). The panel's own calls
 * are lib/goLive.ts.
 */
import { request, type RequestOptions } from "./engine";
import type { StreamStatus } from "../lib/goLive";

export function goLiveStatus(opts?: RequestOptions): Promise<StreamStatus> {
  return request<StreamStatus>("/api/stream/status", opts);
}
