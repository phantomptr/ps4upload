/** What stays picked when the list it was picked from is read again (each time a screen is shown
 *  again): the same one while it is still there, else `fallback`. */
export function keepPick(picked: string, list: readonly string[], fallback: string): string {
  return list.includes(picked) ? picked : fallback;
}
