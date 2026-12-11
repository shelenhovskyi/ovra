// Why a task's copy stays after Clean up, in words for people: the core says
// which rule kept it (`Copies.kept`), so no screen guesses.
import type { KeptWhy } from "../lib/protocol";

export function keptWords(why: KeptWhy): string {
  switch (why.kind) {
    case "working":
      return "an agent still works";
    case "changes":
      return "changes wait for Keep or Discard";
    case "partly_kept":
      return "some changes still wait";
    case "can_undo":
      return "Undo is still possible";
    case "pull_request":
      return "Create pull request goes on from it";
    case "server":
      return "a server still runs in it";
    case "linked":
      return "a linked repository's copy holds work";
    case "git":
      return `git keeps it: ${why.reason}`;
  }
}
