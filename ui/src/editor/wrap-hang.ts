// How far wrapped rows of a line move in (wrap-indent.ts), without CodeMirror:
// the read-only views style their rows with it too.

/** Columns of `line`'s leading spaces and tabs, a tab going on to the next stop of `tabSize`. */
export function indentColumns(line: string, tabSize: number): number {
  let columns = 0;
  for (const char of line) {
    if (char === " ") columns++;
    else if (char === "\t") columns += tabSize - (columns % tabSize);
    else break;
  }
  return columns;
}

/**
 * How many UTF-16 units of `line` must stay on its first row: its leading
 * spaces and tabs and the code point after them, 0 for a line without
 * indentation. Browsers may break right after preserved spaces, so a long
 * first word would leave the first row blank and start under the hang.
 */
export function leadOf(line: string): number {
  let end = 0;
  while (line[end] === " " || line[end] === "\t") end++;
  if (end === 0 || end === line.length) return 0;
  const point = line.codePointAt(end) ?? 0;
  return end + (point > 0xffff ? 2 : 1);
}

/** Past this, a line's wrapped rows keep this much indentation, so a deeply indented line still has room. */
const MAX_HANG = 40;

/** The CSS length wrapped rows of `line` move in by: its indentation and two more columns. */
export function hangOf(line: string, tabSize: number): string {
  return `${Math.min(indentColumns(line, tabSize), MAX_HANG) + 2}ch`;
}
