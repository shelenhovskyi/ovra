import { existsSync } from "node:fs";
import { fakeAgentBin } from "./daemon";
import { resetResults } from "./metrics";

/** The soak needs only the headless build with the fake agent. */
export default function soakSetup(): void {
  if (!existsSync(fakeAgentBin())) throw new Error(`${fakeAgentBin()} not found; run \`just soak\``);
  resetResults();
}
