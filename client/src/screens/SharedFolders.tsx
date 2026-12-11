import { FolderSync } from "lucide-react";

import { PageHeader } from "../components";
import { useTr } from "../state/lang";
import { MeshDriveSection } from "./MeshDrive";
import { ServersSection } from "./Sources";

/**
 * Shared Folders: every folder the app reaches over the network, on one page.
 *
 * - Servers: your NAS and servers (SMB, FTP, FTPS, SFTP, WebDAV, NFS).
 * - Mesh Drive: folders kept the same on every device, with their home on the PS4.
 *
 * Old /sources links land here (?add=1 and ?edit=<id> open the form), and /mesh-drive at its
 * section.
 */
export default function SharedFolders() {
  const tr = useTr();
  return (
    <div className="app-page space-y-10">
      <PageHeader icon={FolderSync} title={tr("nav_sources")} description={tr("shared_folders_description")} />
      <ServersSection />
      <MeshDriveSection />
    </div>
  );
}
