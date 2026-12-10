// The web UI opened over plain http from another device (http://<address>:<port>): browsers keep the
// video decoder and controllers for secure pages, so Play can't show a picture there. Says so before
// Start is pressed, with the ways to a secure page.
import { Callout } from "../../components";
import { useTr } from "../../state/lang";

/** The apps are secure pages of their own, and so is http://localhost. */
export function insecurePage(win: { isSecureContext?: boolean } | undefined = typeof window === "undefined" ? undefined : window): boolean {
  return win?.isSecureContext === false;
}

export function InsecurePageHint() {
  const tr = useTr();
  if (!insecurePage()) return null;
  const origin = window.location.origin;
  return (
    <div data-testid="rp-insecure-page">
      <Callout tone="warn" title={tr("rp_insecure_page")}>
        <ul className="list-disc space-y-1 ps-5">
          <li>{tr("rp_insecure_fix_engine")}</li>
          <li>{tr("rp_insecure_fix_localhost")}</li>
          <li className="[overflow-wrap:anywhere]">{tr("rp_insecure_fix_flag", { origin })}</li>
        </ul>
      </Callout>
    </div>
  );
}
