import { ExternalLink } from "lucide-react";
import { parseChangelog } from "../lib/changelog";
import { releasePageUrl } from "../lib/releases";
import { openLink } from "../lib/webLink";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { ChangelogView } from "./ChangelogView";
import { Dialog } from "./Dialog";

/** A release's notes, as the update check brought them (markdown, in English). */
export function ReleaseNotesBody({ version, notes }: { version: string; notes: string }) {
  const tr = useTr();
  // parseChangelog leaves out what is before the first rule: there is nothing to leave out here.
  if (notes.trim()) return <ChangelogView blocks={parseChangelog(`---\n${notes}`)} />;
  return <p className="text-sm text-[var(--color-muted)]">{tr("update_notes_unavailable", { version })}</p>;
}

/** The notes in a dialog, with a link to the release's page: Details on an update. */
export function ReleaseNotesDialog({ version, notes, onClose }: { version: string; notes: string; onClose: () => void }) {
  const tr = useTr();
  return (
    <Dialog
      wide
      title={tr("whats_new_in", { version })}
      onClose={onClose}
      footer={
        <Button
          size="sm"
          variant="ghost"
          leftIcon={<ExternalLink className="h-3.5 w-3.5" aria-hidden />}
          onClick={() => void openLink(releasePageUrl(version))}
        >
          {tr("whats_new_view_github")}
        </Button>
      }
    >
      <ReleaseNotesBody version={version} notes={notes} />
    </Dialog>
  );
}
