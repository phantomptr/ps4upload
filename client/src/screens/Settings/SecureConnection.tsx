import { useEffect, useState } from "react";
import { useTr } from "../../state/lang";
import { fetchEngineHttps, secureVersionUrl, type EngineHttps } from "../../lib/secureVersion";

/** The engine's HTTPS, as `/api/version` reports it: undefined while asking, null when it is off. */
export function useEngineHttps(): EngineHttps | null | undefined {
  const [https, setHttps] = useState<EngineHttps | null | undefined>(undefined);
  useEffect(() => {
    const ac = new AbortController();
    fetchEngineHttps(ac.signal)
      .then(setHttps)
      .catch(() => {
        if (!ac.signal.aborted) setHttps(null);
      });
    return () => ac.abort();
  }, []);
  return https;
}

/** "Open the secure version": the same page over the engine's HTTPS, for a page that came over
 *  plain http from another device. Nothing when there is no such page to open. */
export function SecureVersionLink({ https }: { https: EngineHttps | null | undefined }) {
  const tr = useTr();
  const url = typeof window === "undefined" ? null : secureVersionUrl(window.location, https ?? null);
  if (!url) return null;
  return (
    <a
      href={url}
      className="inline-flex min-h-9 items-center font-medium text-[var(--color-accent)] underline max-md:min-h-11"
      data-testid="secure-version-link"
    >
      {tr("secure_version_open", undefined, "Open the secure version")}
    </a>
  );
}

/** Settings › Secure connection (the web page only): whether this page is a secure context, the
 *  link to the HTTPS one, and the certificate's fingerprint to check the browser's warning
 *  against. */
export function SecureConnection() {
  const tr = useTr();
  const https = useEngineHttps();
  const secure = typeof window !== "undefined" && window.isSecureContext;
  return (
    <div data-testid="secure-connection">
      <p className="text-xs text-[var(--color-muted)]">{tr(secure ? "secure_conn_is_secure" : "secure_conn_not_secure")}</p>
      {!secure && https && (
        <div className="mt-2 space-y-1 text-xs text-[var(--color-muted)]">
          <SecureVersionLink https={https} />
          <p>{tr("secure_conn_warning_hint")}</p>
        </div>
      )}
      {!secure && https === null && <p className="mt-2 text-xs text-[var(--color-muted)]">{tr("secure_conn_off")}</p>}
      {https && https.sha256 && (
        <div className="mt-3 text-xs">
          <p className="text-[var(--color-muted)]">{tr("secure_conn_fingerprint")}</p>
          <code dir="ltr" className="mt-1 block break-all font-mono text-[11px]" data-testid="secure-fingerprint">
            {https.sha256}
          </code>
        </div>
      )}
    </div>
  );
}
