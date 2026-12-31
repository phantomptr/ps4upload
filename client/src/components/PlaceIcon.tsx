import { Cloud, FolderTree, Globe, HardDrive, Laptop, Monitor, Smartphone, SquareTerminal, type LucideIcon } from "lucide-react";

import { placeById, type PlaceId } from "../lib/places";

const OWN: Partial<Record<PlaceId, LucideIcon>> = {
  windows: Monitor,
  mac: Laptop,
  linux: SquareTerminal,
  phone: Smartphone,
  nextcloud: Cloud,
  openlist: FolderTree,
  server: Globe,
};

/** The kind of place as a picture: a NAS of any brand, a computer, a phone, a cloud drive. */
export function PlaceIcon({ id, className }: { id: PlaceId; className?: string }) {
  const Icon = OWN[id] ?? (placeById(id).group === "cloud" ? Cloud : HardDrive);
  return <Icon className={`h-4 w-4 shrink-0 ${className ?? ""}`} aria-hidden />;
}
