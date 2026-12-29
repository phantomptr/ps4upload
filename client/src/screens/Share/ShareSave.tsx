// Saves › a game › Share: its own file, so the Saves row stays a row.
import { useState } from "react";
import { Share2 } from "lucide-react";
import { Button } from "../../components";
import { useTr } from "../../state/lang";
import { SharePanel } from "./SharePanel";

export function ShareSave({ addr, titleId, name, disabled }: { addr: string; titleId: string; name: string; disabled?: boolean }) {
  const tr = useTr();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        onClick={() => setOpen(true)}
        disabled={disabled}
        aria-label={tr("share_title_of", { name })}
        title={tr("share_with_friend")}
        className="phone:px-3!"
        data-testid="save-share"
      >
        <Share2 className="h-4 w-4" aria-hidden />
        <span className="max-sm:sr-only">{tr("share_go")}</span>
      </Button>
      {open && <SharePanel target={{ titleId, title: name, addr, start: "save" }} onClose={() => setOpen(false)} />}
    </>
  );
}
