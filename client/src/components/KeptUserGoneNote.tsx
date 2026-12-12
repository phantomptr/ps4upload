import { useState } from "react";
import { forgetAccountId, keptUsersGone } from "../lib/accountIdMemory";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Callout } from "./Callout";

/** A user this app set an account ID for is no longer on the PS4: said where the users are
 *  listed, with what happened. Shown until read. */
export function KeptUserGoneNote({ addr, knownUids }: { addr: string; knownUids: readonly number[] }) {
  const tr = useTr();
  // Forgetting one changes storage, not state: count to draw again.
  const [, setRead] = useState(0);
  const gone = keptUsersGone(addr, knownUids);
  if (gone.length === 0) return null;
  return (
    <div className="flex flex-col gap-2" data-testid="account-id-user-gone">
      {gone.map((g) => {
        const user = g.name.trim() || `0x${g.uid.toString(16).padStart(8, "0")}`;
        return (
          <Callout key={g.uid} tone="warn" title={tr("play_setup_user_gone_title", { user })}>
            <div className="flex flex-col items-start gap-2">
              <p>{tr("account_id_user_gone_body", { user, id: g.id })}</p>
              <Button
                size="sm"
                variant="secondary"
                onClick={() => {
                  forgetAccountId(addr, g.uid);
                  setRead((n) => n + 1);
                }}
                data-testid="account-id-user-gone-ok"
              >
                {tr("ok")}
              </Button>
            </div>
          </Callout>
        );
      })}
    </div>
  );
}
