/** The GitHub page of one release. */
export function releasePageUrl(version: string): string {
  return `https://github.com/phantomptr/ps4upload/releases/tag/v${version.replace(/^v/, "")}`;
}
