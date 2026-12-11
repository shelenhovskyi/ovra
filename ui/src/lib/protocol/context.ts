// Mirrors crates/protocol/src/context.rs: what the person adds to a
// task or reply with `@` (docs/specs/task-context.md).

import type { SessionId } from "./agents";
import type { PageId } from "./browser";
import type { IssueComment } from "./pr";
import type { ProjectId } from "./projects";

/** Lines are 1-based. Files and folders are referenced; the agent reads them itself. */
export type ContextWhat =
  | { kind: "file"; path: string }
  | { kind: "folder"; path: string }
  | { kind: "selection"; path: string; from_line: number; to_line: number; text: string }
  | { kind: "problem"; path: string; line: number; severity: string; message: string; source?: string | null }
  | { kind: "terminal"; title: string; text: string }
  | { kind: "page"; page: PageId }
  /** A GitHub issue as `pr.issue` read it. */
  | {
      kind: "issue";
      number: number;
      title: string;
      url: string;
      text: string;
      author?: string;
      comments?: IssueComment[];
    }
  /** The end of a failed CI check's log as `pr.check_log` read it; `pr` is the pull request's number. */
  | { kind: "check"; pr: number; name: string; url?: string | null; text: string }
  /** A PNG, JPEG, GIF or WebP file of the project: an agent that sees images gets the image itself. */
  | { kind: "image"; path: string }
  /** Another task of the project, by its lead's session (`#`): the core adds its title, state, last report and files. */
  | { kind: "task"; task: SessionId }
  /** What the person has open as they send, when they share it (docs/specs/sees.md). */
  | {
      kind: "view";
      tab?: string;
      path?: string;
      /** First and last line on screen. */
      lines?: [number, number];
      cursor?: number;
      selected_lines?: [number, number];
      selected?: string;
    };

/** `confirmed`: the person chose Include on its warning. */
export type ContextItem = ContextWhat & { confirmed?: boolean };

/** Why an item needs the person's Include before it is sent. */
export type ContextWarning = "protected" | "secret_file" | "secret_text";

export type ContextRequest =
  | {
      /** `forbidden` for a path outside the project, `bad_request` for one too large. */
      method: "context.check";
      /** `session`: the task a reply goes to; a page item needs it. */
      params: { project: ProjectId; session?: SessionId; items: ContextItem[] };
    }
  | {
      /**
       * Saves a pasted or dropped file (`data` in base64, 10 MiB at most) as a new
       * attachment in Ovra's data folder, named `name` or like it. Answers `context.attached`.
       */
      method: "context.attach";
      params: { project: ProjectId; name: string; data: string };
    }
  /** Makes the attachments folder, for a drop the app copies there. Answers `context.attached`. */
  | { method: "context.attachments"; params: { project: ProjectId } }
  /** What the project's attachments take. Answers `context.usage`. */
  | { method: "context.usage"; params: { project: ProjectId } }
  /** Removes the project's attachments no message used in the last day. Answers `context.usage`. */
  | { method: "context.clean_up"; params: { project: ProjectId } };

export type ContextResponse =
  /** One note per item, in order: null when it can go as it is. */
  | { type: "context.checked"; data: { notes: (ContextWarning | null)[] } }
  /** The saved file's path, or the attachments folder's. */
  | { type: "context.attached"; data: { path: string } }
  /** The project's attachments: files, bytes, and how many clean-up would remove now. */
  | { type: "context.usage"; data: AttachmentUsage };

export type AttachmentUsage = { files: number; bytes: number; removable: number };

export type ContextResponseFor<M extends ContextRequest["method"]> = M extends "context.check"
  ? Extract<ContextResponse, { type: "context.checked" }>
  : M extends "context.usage" | "context.clean_up"
    ? Extract<ContextResponse, { type: "context.usage" }>
    : Extract<ContextResponse, { type: "context.attached" }>;
