import type { ReactNode } from "react";
import { Dialog } from "../../components";

/** A dialog that is there while `open`. */
export function Modal({
  open = true,
  onClose,
  title,
  titleIcon,
  footer,
  children,
}: {
  open?: boolean;
  onClose: () => void;
  title: string;
  titleIcon?: ReactNode;
  footer?: ReactNode;
  children: ReactNode;
}) {
  if (!open) return null;
  return (
    <Dialog title={title} titleIcon={titleIcon} onClose={onClose} footer={footer}>
      {children}
    </Dialog>
  );
}
