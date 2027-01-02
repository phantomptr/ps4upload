// The shared building blocks. Screens import from here ("../components"); components inside this
// folder import each other by file ("./Button"), never through this barrel, so there are no
// import cycles.
//
// Which one to use:
//
//   Nothing to show     EmptyState     a list or screen that loaded and is empty: icon, title,
//                                      body (what to do), one action. `size="hero"` for a whole
//                                      screen.
//   Something failed    ErrorCard      pass the caught `error` (worded by lib/errorText) and
//                                      `onRetry` for anything the user can repeat. A field's own
//                                      problem sits next to the field instead.
//   Other banners       Callout        tone error | warn | success | info (SuccessCard and
//                                      WarningCard are shorthands).
//   Still loading       Spinner        inside the busy region (mark it aria-busy). A button that
//                                      is working: <Button loading>. A list that is still being
//                       SkeletonRows   read: placeholder rows in its shape (after a short wait).
//   A whole screen      SectionErrorBoundary is already around every screen (App.tsx); wrap a card
//   crashing                           of its own only when it can fail alone (resetKey = what it
//                                      shows).
//   Are you sure?       useConfirm()   `const { confirm, dialog } = useConfirm()`, render {dialog},
//                                      `if (!(await confirm({ title, body, danger, confirmLabel })))
//                                      return;`. `typeToConfirm` / `checkbox` for big wipes;
//                                      `choose({ choices })` for one of a few; `cancelAfterMs` when
//                                      nobody may be there. Never window.confirm (it does nothing in
//                                      the app's window).
//   A message / text    useAlert(), usePrompt()  the app's own, never window.alert / prompt.
//   Android's Back      useBackDismiss(open, close) on a menu or sheet that is not a Dialog.
//   Other modals        Dialog         title + content; focus trap, Escape, scroll lock built in.
//   Speed / time left   RateFigures    `<RateFigures id={job.id} done={bytes} total={total} />`
//                                      ("12 MiB/s · 3 min left", "Stalled"); lib/useRateEta for the
//                                      numbers alone, lib/uploadEta formatEtaSeconds for a time.
//   Status words        Badge          tone neutral | accent | good | warn | bad.
//   Sections of a       Tabs           with `idPrefix` + `panelId`; the panel is role="tabpanel"
//   screen                             aria-labelledby={tabId(idPrefix, value)}.
//   A view switch       SegmentedControl  list / grid, all / failed.
//   Extra row actions   OverflowMenu   the ⋯ button; keep the row's main action a Button.
//   Fields              Input, Select, Textarea, Toggle   labelled, with a hint and an error line.
//   Buttons             Button         variant primary | secondary | ghost | danger; size sm | md |
//                                      lg; loading, leftIcon, rightIcon.
export { Badge, type BadgeProps, type BadgeTone } from "./Badge";
export { Button, type ButtonProps, type ButtonSize, type ButtonVariant } from "./Button";
export { Callout, type CalloutProps, type CalloutTone } from "./Callout";
export { Card, PageHeader, StatusDot } from "./Card";
export {
  useAlert,
  useConfirm,
  usePrompt,
  type AlertOptions,
  type ConfirmChoice,
  type ConfirmOptions,
  type ConfirmResult,
  type PromptOptions,
} from "./ConfirmDialog";
export { Dialog } from "./Dialog";
export { Input, type InputProps } from "./Input";
export { Select, type SelectProps } from "./Select";
export { Textarea, type TextareaProps } from "./Textarea";
export { Toggle } from "./Toggle";
export { EmptyState, type EmptyStateProps } from "./EmptyState";
export { ActionFailed, ErrorCard, OpenConnectionLink, SuccessCard, WarningCard, type ErrorCardProps, type FailedAction } from "./ErrorCard";
export { RootErrorBoundary, SectionErrorBoundary } from "./ErrorBoundary";
export { OverflowMenu, type OverflowMenuItem, type OverflowMenuProps } from "./OverflowMenu";
export { ProgressBar } from "./ProgressBar";
export { RateFigures } from "./RateFigures";
export { SegmentedControl, type Segment, type SegmentedControlProps } from "./SegmentedControl";
export { Skeleton, SkeletonRows } from "./Skeleton";
export { SkipNav } from "./SkipNav";
export { Spinner, type SpinnerProps } from "./Spinner";
export { Tabs, tabId, type Tab, type TabsProps } from "./Tabs";
