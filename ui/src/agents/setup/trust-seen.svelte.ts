// Trusted project settings the person said "Got it" to, remembered in this
// browser by the settings' fingerprint. Seen, the trust card's quiet line
// leaves the Tasks screen; settings that change get a new fingerprint and
// ask again as before, so this only hides what is already trusted.

const KEY = "ovra.trust-seen";

function read(): Record<string, string> {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return typeof value === "object" && value !== null ? (value as Record<string, string>) : {};
  } catch {
    return {};
  }
}

const seen = $state(read());

function save(): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(seen));
  } catch {
    // Storage may be full or blocked: remembered for this window only.
  }
}

export const trustSeen = {
  /** The person said "Got it" to these settings (this fingerprint) of this project. */
  has(project: string, fingerprint: string): boolean {
    return seen[project] === fingerprint;
  },
  mark(project: string, fingerprint: string): void {
    seen[project] = fingerprint;
    save();
  },
  /** Trust was taken back: trusting again shows the line again. */
  forget(project: string): void {
    if (!(project in seen)) return;
    delete seen[project];
    save();
  },
};
