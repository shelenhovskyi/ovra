// Up and Down in a one-line `!` command go through the commands run there
// before, newest first, as a shell's history does; past the newest, Down
// brings back what the person was typing.

export class CommandHistory {
  /** How far back: -1 is the person's own draft. */
  #back = -1;
  #draft = "";

  constructor(private readonly commands: () => string[]) {}

  /** The box's new text for an Up or Down press, or `null` when the press is not the history's. */
  key(event: KeyboardEvent, text: string): string | null {
    const up = event.code === "ArrowUp";
    if ((!up && event.code !== "ArrowDown") || event.shiftKey || event.altKey || event.metaKey || event.ctrlKey)
      return null;
    if (text.includes("\n")) return null;
    const past = this.commands();
    const to = this.#back + (up ? 1 : -1);
    if (to < -1 || to >= past.length) return null;
    if (this.#back === -1) this.#draft = text;
    this.#back = to;
    return to === -1 ? this.#draft : `!${past[past.length - 1 - to]}`;
  }

  /** A command ran: the next Up starts from the newest again. */
  reset(): void {
    this.#back = -1;
    this.#draft = "";
  }
}
