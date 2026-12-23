import { HelperSendButton, HelperSendStatus } from "./HelperSendStatus";

/** Sends the helper to this PS4, from where its absence is what is in the way, and says there how
 *  that goes. */
export function SendHelperHere({ addr, name, how = "play" }: { addr: string; name?: string; how?: string }) {
  return (
    <div className="flex flex-col items-start gap-2 text-start">
      <HelperSendButton size="sm" addr={addr} name={name} how={how} testId="play-send-helper" />
      <HelperSendStatus addr={addr} name={name} />
    </div>
  );
}
