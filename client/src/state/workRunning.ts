import { useActivity } from "./activity";
import { useRemotePlayStore } from "./remotePlay";

/** Whether a reload of the window would interrupt something: a job that runs, or a stream. */
export function useWorkRunning(): boolean {
  const job = useActivity((s) => s.entries.some((e) => e.outcome === "running"));
  const stream = useRemotePlayStore((s) => s.stream !== null);
  return job || stream;
}
