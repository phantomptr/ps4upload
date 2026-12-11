/** The folders on the PS4 where package files are put for installing: /data/pkg, and each USB or
 *  extended drive's top folder. `mounts`: where its drives are. Pure. */
export function packageFolders(mounts: readonly string[]): string[] {
  const drives = mounts.filter((m) => /^\/mnt\/(usb|ext)\d+$/.test(m)).sort();
  return ["/data/pkg", ...drives];
}
