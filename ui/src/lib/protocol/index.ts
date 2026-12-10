// Mirrors crates/protocol/src/. One file per domain, like the Rust side.

import type {
  AgentsEvent,
  AgentsRequest,
  AgentsResponse,
  CheckpointMethod,
  CheckpointResponseFor,
  TerminalConversationMethod,
  TerminalConversationResponseFor,
} from "./agents";
import type { AppsEvent, AppsRequest, AppsResponse, AppsResponseFor } from "./apps";
import type { AuditLogEvent, AuditRequest, AuditResponse } from "./audit";
import type { BoardEvent, BoardRequest, BoardResponse, BoardResponseFor } from "./board";
import type { BrowserEvent, BrowserRequest, BrowserResponse, BrowserResponseFor } from "./browser";
import type { CatalogRequest, CatalogResponse } from "./catalog";
import type { ComputerEvent, ComputerRequest, ComputerResponse, ComputerResponseFor } from "./computer";
import type { ContextRequest, ContextResponse, ContextResponseFor } from "./context";
import type { CoordinatorEvent, CoordinatorRequest, CoordinatorResponse, CoordinatorResponseFor } from "./coordinator";
import type { DbEvent, DbRequest, DbResponse, DbResponseFor } from "./db";
import type { DebugEvent, DebugRequest, DebugResponse, DebugResponseFor } from "./debug";
import type { DesktopEvent, DesktopRequest, DesktopResponse, DesktopResponseFor } from "./desktop";
import type { ExtEvent, ExtRequest, ExtResponse, ExtResponseFor } from "./ext";
import type { FsEvent, FsRequest, FsResponse } from "./fs";
import type { GitRequest, GitResponse, GitResponseFor } from "./git";
import type { GrammarsRequest, GrammarsResponse } from "./grammars";
import type { InfoEvent, InfoRequest, InfoResponse, InfoResponseFor } from "./info";
import type { LogsRequest, LogsResponse, LogsResponseFor } from "./logs";
import type { LspEvent, LspRequest, LspResponse } from "./lsp";
import type { NetRequestMsg, NetResponse } from "./net";
import type { NetproxyEvent, NetproxyRequest, NetproxyResponse } from "./netproxy";
import type { OnDeviceEvent, OnDeviceRequest, OnDeviceResponse, OnDeviceResponseFor } from "./ondevice";
import type { OpenRequest } from "./open";
import type { OrchestrationEvent, OrchestrationRequest, OrchestrationResponse } from "./orchestration";
import type { PermissionsEvent, PermissionsRequest, PermissionsResponse } from "./permissions";
import type { PolicyEvent, PolicyRequest, PolicyResponse } from "./policy";
import type { PowerEvent, PowerRequest, PowerResponse } from "./power";
import type { PrEvent, PrRequest, PrResponse, PrResponseFor } from "./pr";
import type { ProfilesEvent, ProfilesRequest, ProfilesResponse, ProfilesResponseFor } from "./profiles";
import type { ProjectsEvent, ProjectsRequest, ProjectsResponse } from "./projects";
import type { RemoteEvent, RemoteRequest, RemoteResponse, RemoteResponseFor } from "./remote";
import type { ResourcesEvent } from "./resources";
import type { ReviewEvent, ReviewRequest, ReviewResponse } from "./review";
import type { SchedulesEvent, SchedulesRequest, SchedulesResponse, SchedulesResponseFor } from "./schedules";
import type { SearchEvent, SearchRequest, SearchResponse } from "./search";
import type { SecretsEvent, SecretsRequest, SecretsResponse } from "./secrets";
import type { ServersEvent, ServersRequest, ServersResponse, ServersResponseFor } from "./servers";
import type { SetupRequest, SetupResponse } from "./setup";
import type { ShellEvent, ShellRequest, ShellResponse, ShellResponseFor } from "./shell";
import type { SimulatorRequest, SimulatorResponse, SimulatorResponseFor } from "./simulator";
import type { SshEvent, SshRequest, SshResponse, SshResponseFor } from "./ssh";
import type { StatsRequest, StatsResponse, StatsResponseFor } from "./stats";
import type { TeamEvent, TeamRequest, TeamResponse, TeamResponseFor } from "./team";
import type { TerminalsEvent, TerminalsRequest, TerminalsResponse } from "./terminals";
import type { TunnelsEvent, TunnelsRequest, TunnelsResponse, TunnelsResponseFor } from "./tunnels";
import type { UpdateEvent, UpdateRequest, UpdateResponse } from "./update";

export type * from "./agents";
export type * from "./apps";
export type * from "./audit";
export type * from "./board";
export type * from "./browser";
export type * from "./catalog";
export type * from "./computer";
export type * from "./context";
export type * from "./coordinator";
export type * from "./db";
export type * from "./debug";
export type * from "./desktop";
export type * from "./ext";
export type * from "./fs";
export type * from "./git";
// `review.ts` has its own `GitChange` (a review item's changed git file); the
// index exports the git panel's.
export type { GitChange } from "./git";
export type * from "./grammars";
export type * from "./info";
export type * from "./levels";
export type * from "./logs";
export type * from "./lsp";
// `servers.ts` and `lsp.ts` both have `ServerId` and `ServerInfo`; the index
// exports the language servers' and names the managed servers' apart.
export type { ServerId, ServerInfo } from "./lsp";
export type * from "./net";
export type * from "./netproxy";
export type * from "./ondevice";
export type * from "./open";
export type * from "./orchestration";
export type * from "./permissions";
export type * from "./policy";
export type * from "./power";
export type * from "./pr";
export type * from "./profiles";
export type * from "./projects";
export type * from "./remote";
export type * from "./resources";
export type * from "./review";
export type * from "./schedules";
export type * from "./search";
export type * from "./secrets";
export type * from "./servers";
export type { ServerId as DevServerId, ServerInfo as DevServerInfo } from "./servers";
export type * from "./setup";
export type * from "./shell";
export type * from "./simulator";
export type * from "./ssh";
export type * from "./stats";
export type * from "./team";
export type * from "./terminals";
export type * from "./tunnels";
export type * from "./update";

export type Request =
  | InfoRequest
  | ProjectsRequest
  | FsRequest
  | OpenRequest
  | TerminalsRequest
  | AgentsRequest
  | PermissionsRequest
  | ReviewRequest
  | OrchestrationRequest
  | SearchRequest
  | PolicyRequest
  | SecretsRequest
  | AuditRequest
  | NetproxyRequest
  | GitRequest
  | LspRequest
  | LogsRequest
  | NetRequestMsg
  | ServersRequest
  | BrowserRequest
  | PrRequest
  | PowerRequest
  | OnDeviceRequest
  | GrammarsRequest
  | UpdateRequest
  | SimulatorRequest
  | ContextRequest
  | BoardRequest
  | RemoteRequest
  | SetupRequest
  | CatalogRequest
  | SshRequest
  | SchedulesRequest
  | ShellRequest
  | StatsRequest
  | CoordinatorRequest
  | ExtRequest
  | TeamRequest
  | DbRequest
  | TunnelsRequest
  | AppsRequest
  | ProfilesRequest
  | DesktopRequest
  | DebugRequest
  | ComputerRequest;

export type Response =
  | InfoResponse
  | ProjectsResponse
  | FsResponse
  | TerminalsResponse
  | AgentsResponse
  | PermissionsResponse
  | ReviewResponse
  | OrchestrationResponse
  | SearchResponse
  | PolicyResponse
  | SecretsResponse
  | AuditResponse
  | NetproxyResponse
  | GitResponse
  | LspResponse
  | LogsResponse
  | NetResponse
  | ServersResponse
  | BrowserResponse
  | PrResponse
  | PowerResponse
  | OnDeviceResponse
  | GrammarsResponse
  | UpdateResponse
  | SimulatorResponse
  | ContextResponse
  | BoardResponse
  | RemoteResponse
  | SetupResponse
  | CatalogResponse
  | SshResponse
  | SchedulesResponse
  | ShellResponse
  | StatsResponse
  | CoordinatorResponse
  | ExtResponse
  | TeamResponse
  | DbResponse
  | TunnelsResponse
  | AppsResponse
  | ProfilesResponse
  | DesktopResponse
  | DebugResponse
  | ComputerResponse
  | { type: "ok" };

export type CoreEvent =
  | InfoEvent
  | ProjectsEvent
  | FsEvent
  | TerminalsEvent
  | AgentsEvent
  | PermissionsEvent
  | ReviewEvent
  | OrchestrationEvent
  | SearchEvent
  | PolicyEvent
  | SecretsEvent
  | AuditLogEvent
  | NetproxyEvent
  | LspEvent
  | ServersEvent
  | BrowserEvent
  | PrEvent
  | ResourcesEvent
  | PowerEvent
  | OnDeviceEvent
  | UpdateEvent
  | ExtEvent
  | BoardEvent
  | RemoteEvent
  | SshEvent
  | SchedulesEvent
  | ShellEvent
  | CoordinatorEvent
  | TeamEvent
  | DbEvent
  | TunnelsEvent
  | AppsEvent
  | ProfilesEvent
  | DesktopEvent
  | DebugEvent
  | ComputerEvent;

export type ErrorCode = "bad_request" | "not_found" | "conflict" | "forbidden" | "unavailable" | "internal";

export type ProtocolError = { code: ErrorCode; message: string };

export type ServerFrame =
  | { id: number; result: Response }
  | { id: number | null; error: ProtocolError }
  | { event: CoreEvent };

/** Answers looked up by method, not by one more nested condition: the
 * chain below is at TypeScript's depth limit. */
type ByMethod = { [M in TunnelsRequest["method"]]: TunnelsResponseFor<M> } & {
  [M in AppsRequest["method"]]: AppsResponseFor<M>;
};

/** The response type a given request method resolves to. */
export type ResponseFor<R extends Request> = R extends InfoRequest
  ? InfoResponseFor<R["method"]>
  : R extends { method: "projects.list" | "projects.remove" }
    ? Extract<Response, { type: "projects.list" }>
    : R extends {
          method:
            | "projects.add"
            | "projects.open"
            | "projects.trust"
            | "projects.create"
            | "projects.rename"
            | "projects.relocate";
        }
      ? Extract<Response, { type: "projects.project" }>
      : R extends { method: "projects.get_state" }
        ? Extract<Response, { type: "projects.state" }>
        : R extends {
              method:
                | "projects.set_state"
                | "projects.clone_cancel"
                | "projects.set_shown"
                | "projects.rename_group"
                | "projects.ungroup"
                | "projects.set_read_only"
                | "projects.move";
            }
          ? { type: "ok" }
          : R extends { method: "fs.list_dir" }
            ? Extract<Response, { type: "fs.dir" }>
            : R extends { method: "fs.read_file" }
              ? Extract<Response, { type: "fs.file" }>
              : R extends { method: "fs.read_outside" }
                ? Extract<Response, { type: "fs.file" | "fs.dir" }>
                : R extends { method: "fs.read_part" }
                  ? Extract<Response, { type: "fs.part" }>
                  : R extends { method: "fs.write_file" }
                    ? Extract<Response, { type: "fs.written" }>
                    : R extends { method: "fs.list_files" }
                      ? Extract<Response, { type: "fs.files" }>
                      : R extends {
                            method:
                              | "open.external"
                              | "open.url"
                              | "open.reveal"
                              | "open.default"
                              | "open.with"
                              | "open.reveal_outside"
                              | "open.default_outside"
                              | "fs.create"
                              | "fs.rename"
                              | "fs.copy"
                              | "fs.trash";
                          }
                        ? { type: "ok" }
                        : R extends { method: "terminals.open" }
                          ? Extract<Response, { type: "terminals.opened" }>
                          : R extends { method: "terminals.scrollback" }
                            ? Extract<Response, { type: "terminals.scrollback" }>
                            : R extends { method: "terminals.commands" | "terminals.agents" }
                              ? Extract<
                                  Response,
                                  {
                                    type: R extends { method: "terminals.agents" }
                                      ? "terminals.agents"
                                      : "terminals.commands";
                                  }
                                >
                              : R extends { method: "agents.list" }
                                ? Extract<Response, { type: "agents.list" }>
                                : R extends { method: "agents.history" }
                                  ? Extract<Response, { type: "agents.history" }>
                                  : R extends { method: "agents.start" | "agents.resume" }
                                    ? Extract<Response, { type: "agents.session" }>
                                    : R extends { method: "agents.transcript" }
                                      ? Extract<Response, { type: "agents.transcript" }>
                                      : R extends { method: "agents.providers" }
                                        ? Extract<Response, { type: "agents.providers" }>
                                        : R extends { method: "agents.setup" | "agents.set_path" }
                                          ? Extract<Response, { type: "agents.setup" }>
                                          : R extends {
                                                method:
                                                  | "agents.accounts"
                                                  | "agents.save_account"
                                                  | "agents.remove_account"
                                                  | "agents.sign_in";
                                              }
                                            ? Extract<Response, { type: "agents.accounts" }>
                                            : R extends { method: "agents.project_config" }
                                              ? Extract<Response, { type: "agents.project_config" }>
                                              : R extends { method: "agents.capacity" }
                                                ? Extract<Response, { type: "agents.capacity" }>
                                                : R extends { method: "agents.limit" | "agents.set_limit" }
                                                  ? Extract<Response, { type: "agents.limit" }>
                                                  : R extends {
                                                        method: "agents.research_limit" | "agents.set_research_limit";
                                                      }
                                                    ? Extract<Response, { type: "agents.research_limit" }>
                                                    : R extends { method: "agents.terminal" | "agents.set_terminal" }
                                                      ? Extract<Response, { type: "agents.terminal" }>
                                                      : R extends {
                                                            method: "agents.person_env" | "agents.set_person_env";
                                                          }
                                                        ? Extract<Response, { type: "agents.person_env" }>
                                                        : R extends {
                                                              method:
                                                                | "agents.access_switches"
                                                                | "agents.set_access_switches";
                                                            }
                                                          ? Extract<Response, { type: "agents.access_switches" }>
                                                          : R extends { method: "agents.screen" }
                                                            ? Extract<Response, { type: "agents.screen" }>
                                                            : R extends { method: "permissions.pending" }
                                                              ? Extract<Response, { type: "permissions.pending" }>
                                                              : R extends {
                                                                    method:
                                                                      | "terminals.input"
                                                                      | "terminals.resize"
                                                                      | "terminals.close"
                                                                      | "terminals.take"
                                                                      | "agents.send"
                                                                      | "agents.screen_input"
                                                                      | "agents.screen_resize"
                                                                      | "agents.queue"
                                                                      | "agents.unqueue"
                                                                      | "agents.cancel_plan_wait"
                                                                      | "agents.approve_plan"
                                                                      | "agents.rename"
                                                                      | "agents.interrupt"
                                                                      | "agents.stop"
                                                                      | "agents.set_access"
                                                                      | "agents.grant"
                                                                      | "agents.revoke"
                                                                      | "agents.set_default_account"
                                                                      | "agents.set_project_account"
                                                                      | "permissions.answer"
                                                                      | "review.comment"
                                                                      | "review.run_check"
                                                                      | "orchestration.stop"
                                                                      | "orchestration.retry_setup"
                                                                      | "orchestration.remove_leftover"
                                                                      | "search.cancel";
                                                                  }
                                                                ? { type: "ok" }
                                                                : PhaseThreeResponseFor<R>;

/** `ResponseFor` for the review and orchestration domains. */
type PhaseThreeResponseFor<R extends Request> = R extends { method: "projects.folders" }
  ? Extract<Response, { type: "projects.folders" }>
  : R extends { method: "projects.groups" }
    ? Extract<Response, { type: "projects.groups" }>
    : R extends { method: "projects.group" }
      ? Extract<Response, { type: "projects.group" }>
      : R extends { method: "projects.shown" }
        ? Extract<Response, { type: "projects.shown" }>
        : R extends { method: "projects.clone" }
          ? Extract<Response, { type: "projects.clone_started" }>
          : R extends { method: "review.list" }
            ? Extract<Response, { type: "review.list" }>
            : R extends { method: "review.diff" }
              ? Extract<Response, { type: "review.diff" }>
              : R extends { method: "review.last_step" }
                ? Extract<Response, { type: "review.last_step" }>
                : R extends { method: "review.file" }
                  ? Extract<Response, { type: "review.file" }>
                  : R extends { method: "review.check_log" }
                    ? Extract<Response, { type: "review.check_log" }>
                    : R extends { method: "review.warnings" }
                      ? Extract<Response, { type: "review.warnings" }>
                      : R extends { method: "review.update" }
                        ? Extract<Response, { type: "review.updated" }>
                        : R extends { method: "review.auto_keep" | "review.set_auto_keep" }
                          ? Extract<Response, { type: "review.auto_keep" }>
                          : R extends {
                                method:
                                  | "review.approve"
                                  | "review.reject"
                                  | "review.undo_reject"
                                  | "review.resolve"
                                  | "review.take"
                                  | "review.undo_take"
                                  | "review.undo_keep"
                                  | "review.discard_hunk"
                                  | "review.undo_discard";
                              }
                            ? Extract<Response, { type: "review.done" }>
                            : R extends { method: "orchestration.start" | "orchestration.unlink" }
                              ? Extract<Response, { type: "orchestration.task" }>
                              : R extends { method: "orchestration.list" }
                                ? Extract<Response, { type: "orchestration.list" }>
                                : R extends { method: "orchestration.leftovers" }
                                  ? Extract<Response, { type: "orchestration.leftovers" }>
                                  : R extends {
                                        method:
                                          | "orchestration.ready"
                                          | "orchestration.set_ready"
                                          | "orchestration.use_setup";
                                      }
                                    ? Extract<Response, { type: "orchestration.ready" }>
                                    : R extends { method: "search.start" }
                                      ? Extract<Response, { type: "search.started" }>
                                      : R extends { method: "policy.get" | "policy.set" }
                                        ? Extract<Response, { type: "policy.policy" }>
                                        : R extends { method: "secrets.list" }
                                          ? Extract<Response, { type: "secrets.list" }>
                                          : R extends { method: "secrets.set" | "secrets.remove" }
                                            ? { type: "ok" }
                                            : R extends { method: "audit.list" }
                                              ? Extract<Response, { type: "audit.entries" }>
                                              : R extends {
                                                    method: "netproxy.get_allowlist" | "netproxy.set_allowlist";
                                                  }
                                                ? Extract<Response, { type: "netproxy.allowlist" }>
                                                : R extends GitRequest
                                                  ? GitResponseFor<R["method"]>
                                                  : R extends { method: "lsp.status" }
                                                    ? Extract<Response, { type: "lsp.status" }>
                                                    : R extends { method: "lsp.start" }
                                                      ? Extract<Response, { type: "lsp.server" }>
                                                      : R extends { method: "lsp.send" | "lsp.stop" }
                                                        ? { type: "ok" }
                                                        : LaterResponseFor<R>;

/** The rest of `ResponseFor`, split off so TypeScript keeps up. */
type LaterResponseFor<R extends Request> = R extends ServersRequest
  ? ServersResponseFor<R["method"]>
  : R extends BrowserRequest
    ? BrowserResponseFor<R["method"]>
    : R extends { method: CheckpointMethod }
      ? CheckpointResponseFor<R["method"]>
      : R extends { method: TerminalConversationMethod }
        ? TerminalConversationResponseFor<R["method"]>
        : R extends PrRequest
          ? PrResponseFor<R["method"]>
          : R extends PowerRequest | GrammarsRequest | UpdateRequest
            ? R extends PowerRequest
              ? PowerResponse
              : R extends GrammarsRequest
                ? GrammarsResponse
                : UpdateResponse
            : R extends ContextRequest
              ? ContextResponseFor<R["method"]>
              : R extends BoardRequest
                ? BoardResponseFor<R["method"]>
                : R extends RemoteRequest
                  ? RemoteResponseFor<R["method"]>
                  : R extends SetupRequest
                    ? SetupResponse
                    : R extends CatalogRequest
                      ? R["method"] extends "catalog.list"
                        ? Extract<CatalogResponse, { type: "catalog.items" }>
                        : R["method"] extends "catalog.read_personal"
                          ? Extract<CatalogResponse, { type: "catalog.file" }>
                          : R["method"] extends "catalog.write_personal"
                            ? Extract<CatalogResponse, { type: "catalog.written" }>
                            : R["method"] extends "catalog.market"
                              ? Extract<CatalogResponse, { type: "catalog.market" }>
                              : { type: "ok" }
                      : R extends SshRequest
                        ? SshResponseFor<R["method"]>
                        : R extends { method: "agents.resume_interrupted" | "agents.go_on" }
                          ? Extract<Response, { type: "agents.resumed" }>
                          : R extends { method: "agents.aside" }
                            ? Extract<Response, { type: "agents.aside" }>
                            : R extends { method: "agents.background_output" }
                              ? Extract<Response, { type: "agents.background_output" }>
                              : R extends { method: "agents.stop_background" }
                                ? Extract<Response, { type: "ok" }>
                                : R extends { method: "agents.context" }
                                  ? Extract<Response, { type: "agents.context" }>
                                  : R extends { method: "agents.plan_usage" }
                                    ? Extract<Response, { type: "agents.plan_usage" }>
                                    : R extends { method: "agents.edit" }
                                      ? Extract<Response, { type: "agents.edited" | "agents.edit_needs_include" }>
                                      : R extends SchedulesRequest
                                        ? SchedulesResponseFor<R["method"]>
                                        : R extends CoordinatorRequest
                                          ? CoordinatorResponseFor<R["method"]>
                                          : R extends ShellRequest
                                            ? ShellResponseFor<R["method"]>
                                            : R extends StatsRequest
                                              ? StatsResponseFor<R["method"]>
                                              : R extends SimulatorRequest
                                                ? SimulatorResponseFor<R["method"]>
                                                : R extends ExtRequest
                                                  ? ExtResponseFor<R["method"]>
                                                  : R extends TeamRequest
                                                    ? TeamResponseFor<R["method"]>
                                                    : R extends LogsRequest
                                                      ? LogsResponseFor<R["method"]>
                                                      : R extends DbRequest
                                                        ? DbResponseFor<R["method"]>
                                                        : R extends TunnelsRequest | AppsRequest
                                                          ? ByMethod[R["method"]]
                                                          : R extends ProfilesRequest
                                                            ? ProfilesResponseFor<R["method"]>
                                                            : R extends DesktopRequest
                                                              ? DesktopResponseFor<R["method"]>
                                                              : R extends NetRequestMsg
                                                                ? NetResponse
                                                                : R extends DebugRequest
                                                                  ? DebugResponseFor<R["method"]>
                                                                  : R extends ComputerRequest
                                                                    ? ComputerResponseFor<R["method"]>
                                                                    : R extends { method: "agents.watch_text" }
                                                                      ? Extract<Response, { type: "agents.watch_text" }>
                                                                      : LastResponseFor<R>;

/** The newest domains, split off again so TypeScript keeps up. */
type LastResponseFor<R extends Request> = R extends OnDeviceRequest ? OnDeviceResponseFor<R["method"]> : never;
