import type { SessionId } from "./agents";
import type { ProjectId } from "./projects";

export type TerminalId = string;

/** Size in character cells. */
export type TermSize = { cols: number; rows: number };

export type TerminalsRequest =
  /** `cwd`: a project-relative folder to start in; the project root when left out. */
  /**
   * In the project root, the project-relative `cwd`, or the folder of the task `session` (over `cwd`).
   * `run`: a program and its arguments (no shell) run instead of the shell; the terminal ends when it does.
   */
  | {
      method: "terminals.open";
      params: { project: ProjectId; size: TermSize; cwd?: string; session?: SessionId; run?: string[] };
    }
  | { method: "terminals.input"; params: { id: TerminalId; data: string } }
  | { method: "terminals.resize"; params: { id: TerminalId; size: TermSize } }
  | { method: "terminals.close"; params: { id: TerminalId } }
  /** The kept tail of the output; an ended terminal answers until it is closed. */
  | { method: "terminals.scrollback"; params: { id: TerminalId } }
  /** The commands that run in terminals now, besides their shells; `terminals.command` tells of each change. */
  | { method: "terminals.commands" }
  /** The terminals agents opened (`term_open`) and still have; `terminals.agents` tells of each change. */
  | { method: "terminals.agents" }
  /** The person takes an agent's terminal over, or gives it back; while taken the agent's keys are refused. */
  | { method: "terminals.take"; params: { id: TerminalId; taken: boolean } };

/** A terminal an agent opened for an interactive command and drives with keys. */
export type AgentTerminal = {
  id: TerminalId;
  session: SessionId;
  project: ProjectId;
  /** What it is for, in the agent's few words. */
  description: string;
  /** The command it runs, as the agent gave it. */
  command: string;
  /** The person took it over: the agent's keys are refused. */
  taken: boolean;
};

/** A command a terminal's shell runs in the foreground, like `just e2e`. */
export type CommandNow = {
  /** Its command line, cut to a few hundred characters. */
  line: string;
  /** When the terminal was first seen running it, ms since the Unix epoch. */
  since_ms: number;
};

export type TerminalCommand = { id: TerminalId } & CommandNow;

export type TerminalsResponse =
  | { type: "terminals.opened"; data: { id: TerminalId } }
  /** About the last 1 MiB of output, up to and including output event `seq` (0: none yet). */
  | { type: "terminals.scrollback"; data: { data: string; seq: number } }
  | { type: "terminals.commands"; data: { commands: TerminalCommand[] } }
  | { type: "terminals.agents"; data: { terminals: AgentTerminal[] } };

export type TerminalsEvent =
  /**
   * UTF-8 text; a character split across reads arrives whole in the later chunk.
   * `seq` counts one terminal's output events from 1, so a gap shows missed output.
   */
  | { type: "terminals.output"; data: { id: TerminalId; data: string; seq: number } }
  /** `code` is null when the shell was killed by a signal. */
  | { type: "terminals.exited"; data: { id: TerminalId; code: number | null } }
  /** The shell started running `command` in the foreground, or (null) is back at its prompt. Windows never tells. */
  | { type: "terminals.command"; data: { id: TerminalId; command: CommandNow | null } }
  /** Agents' terminals changed: all of them now. */
  | { type: "terminals.agents"; data: { terminals: AgentTerminal[] } };
