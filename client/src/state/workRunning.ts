import { useActivity } from "./activity";
import { useRpLive } from "./rpLive";

/** Whether a reload of the window would interrupt something: a job that runs, or a stream. */
export function useWorkRunning(): boolean {
  const job = useActivity((s) => s.entries.some((e) => e.outcome === "running"));
  const stream = useRpLive((s) => s.live !== null);
  return job || stream;
}
