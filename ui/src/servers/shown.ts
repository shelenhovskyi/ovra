// A command from `.ovra/servers.json` as the person reads it before it runs
// without a sandbox (ConfirmCommand.svelte). Agents can write that file, so
// nothing may look other than it is: each argument stands apart (quoted as a
// shell would), and characters that hide or reorder text show as escapes.

/** Characters that draw nothing, move text or look like a plain space. */
const HIDDEN = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Co}\p{Cn}]|(?! )\p{Zs}/gu;

/** `text` with every hidden character as a visible `\u{...}` escape. */
export function shownText(text: string): string {
  return text.replace(HIDDEN, (c) => `\\u{${(c.codePointAt(0) ?? 0).toString(16)}}`);
}

/** One argument, quoted when a shell would split or read it otherwise. */
export function shownArg(arg: string): string {
  const text = shownText(arg);
  return /^[\w./:=@%+,-]+$/.test(text) ? text : `'${text.replaceAll("'", `'\\''`)}'`;
}

/** The whole command, its arguments told apart. */
export function shownCommand(command: string[]): string {
  return command.map(shownArg).join(" ");
}
