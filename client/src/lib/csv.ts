/** CSV text (RFC 4180): a cell with a comma, quote or line break is quoted, quotes doubled. A
 *  cell starting with = + - @ gets a leading ' so a spreadsheet does not run it as a formula. */
export function csvCell(v: string | number): string {
  let s = String(v);
  if (/^[=+\-@]/.test(s)) s = `'${s}`;
  return /[",\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
}

export function toCsv(rows: (string | number)[][]): string {
  return rows.map((r) => r.map(csvCell).join(",")).join("\r\n") + "\r\n";
}
