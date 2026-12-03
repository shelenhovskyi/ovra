// Words for the screenshots an agent took in its browser, shown in Reviews
// as what the agent saw when it checked its work.
import type { RecordingInfo, ShotInfo } from "../lib/protocol";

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

/** Whole seconds, at least 1 once anything ran: "12 s". */
export function seconds(ms: number): string {
  return `${ms > 0 ? Math.max(1, Math.round(ms / 1000)) : 0} s`;
}

/** A recording by its page and length: "Shop, 12 s". */
export function recordingCaption(recording: RecordingInfo): string {
  return `${shotCaption(recording)}, ${seconds(recording.ms)}`;
}

/** The quiet line that opens them: "Recording from the agent's browser, 12 s", or a count. */
export function recordingsLabel(recordings: RecordingInfo[]): string {
  const [only] = recordings;
  if (recordings.length === 1 && only) return `Recording from the agent's browser, ${seconds(only.ms)}`;
  return `${recordings.length} recordings from the agent's browser`;
}
