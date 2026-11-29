// Words for the screenshots an agent took in its browser, shown in Reviews
// as what the agent saw when it checked its work.
import type { ShotInfo } from "../lib/protocol";

/** The quiet line that opens them: "2 screenshots from the agent's browser". */
export function shotsLabel(count: number): string {
  return `${count} ${count === 1 ? "screenshot" : "screenshots"} from the agent's browser`;
}

/** The page's title, else its address without the scheme. Both come from the page. */
export function shotCaption(shot: ShotInfo): string {
  const title = shot.title.trim();
  if (title) return title;
  return shot.url.replace(/^[a-z]+:\/\//i, "") || "Untitled page";
}
