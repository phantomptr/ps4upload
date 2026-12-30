import { BookOpen } from "lucide-react";
import { Link } from "react-router";
import { faqLink } from "../lib/faq";
import { useTr } from "../state/lang";

/** Shown while no PS4 is in the app: the FAQ's answer from the network to the first game and save
 *  backups. */
export function FirstStepsLink() {
  const tr = useTr();
  return (
    <Link
      to={faqLink("connect")}
      data-testid="first-steps-link"
      className="inline-flex min-h-11 items-center gap-2 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
    >
      <BookOpen size={16} aria-hidden className="shrink-0" />
      {tr("cs_first_steps_link")}
    </Link>
  );
}
