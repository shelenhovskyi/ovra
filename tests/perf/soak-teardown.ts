import { summarize } from "./global-teardown";

/** The soak's table: its targets only. */
export default function soakTeardown(): void {
  summarize("Soak", (name) => name.startsWith("soak."));
}
