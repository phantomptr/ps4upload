// The one button in the app that asks for support, and its twin that opens Thanks & Support.
// Warm and a little alive (a heart that beats now and then) so it reads as a thank-you, not one
// more setting; the heart holds still for anyone who turned motion down.

import { Heart } from "lucide-react";
import { useNavigate } from "react-router";
import { openExternal } from "../lib/desktop";
import { KOFI_URL } from "../lib/support";
import { useTr } from "../state/lang";

const CLASS =
  "support-button inline-flex min-h-9 items-center gap-1.5 whitespace-nowrap rounded-full px-4 text-xs font-semibold";

/** Opens Ko-fi. */
export function SupportButton({ className = "" }: { className?: string }) {
  const tr = useTr();
  return (
    <button type="button" onClick={() => void openExternal(KOFI_URL)} className={`${CLASS} ${className}`}>
      <Heart size={13} aria-hidden fill="currentColor" className="support-heart shrink-0" />
      {tr("support_coffee")}
    </button>
  );
}

/** Opens the Thanks & Support screen. */
export function ThanksButton({ className = "" }: { className?: string }) {
  const tr = useTr();
  const navigate = useNavigate();
  return (
    <button type="button" onClick={() => navigate("/thanks")} className={`${CLASS} ${className}`}>
      <Heart size={13} aria-hidden fill="currentColor" className="support-heart shrink-0" />
      {tr("thanks_nav")}
    </button>
  );
}
