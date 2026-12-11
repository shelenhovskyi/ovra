import type { CoordinatorEntry } from "../lib/protocol";

/**
 * Whether the person has news in `entry`, as the core counts unread lines (`Said::is_news`): the row's
 * dot and the conversation's "New" line. Both sides check every kind against
 * `lib/protocol/coordinator-news.json`.
 */
export function isNews(entry: CoordinatorEntry): boolean {
  switch (entry.kind) {
    case "report":
      return !entry.quiet && !entry.items.every((i) => i.by_you);
    // Receipts of what the person's own line asked for: news only in what went wrong.
    case "started":
    case "forwarded":
    case "handed_to":
    case "closed":
      return false;
    case "resumed":
      return (entry.not_resumed ?? []).length > 0;
    case "answered":
      return (entry.left ?? []).length > 0;
    // Said beside the reply that brings the news (the next steps offered under it, too); the person's own.
    case "remembered":
    case "lesson":
    case "planned":
    case "settings":
    case "skill":
    case "applied":
    case "next":
    case "needs_acts":
    case "you":
    case "reacted":
    case "edited":
    case "fresh":
      return false;
    default:
      return true;
  }
}
