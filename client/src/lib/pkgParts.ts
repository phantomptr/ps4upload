/** A package in parts on the PS4: which files are later parts, by their names. The helper has the last
 *  word on what belongs to a set (payload/src/pkg_parts.h). Pure. */

const NAMED = /^(.*)_(\d{1,9})(\.pkg)$/i;

/** `name` can be a later part ("Game_1.pkg") of a package whose first part lies beside it
 *  ("Game_0.pkg"). It can also be a package of its own: its header tells. */
export function mayBeLaterPart(name: string, siblings: readonly { name: string }[]): boolean {
  const m = NAMED.exec(name);
  if (!m || Number(m[2]) === 0) return false;
  return siblings.some((s) => {
    const first = NAMED.exec(s.name);
    return !!first && first[1] === m[1] && /^0{1,3}$/.test(first[2]);
  });
}
