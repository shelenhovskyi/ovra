// The branch menu's own state where the git panel is not open (the top bar):
// the branches, and a switch or a new branch, one at a time. The panel's
// `GitModel` does the same and more; `BranchSource` is what the menu needs of either.
import { announce } from "../kit/announce.svelte";
import type { BranchInfo, ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { type GitError, type GitModel, message, sentence } from "./model.svelte";

export type BranchSource = Pick<GitModel, "branches" | "busy" | "error" | "loadBranches" | "switchTo" | "createBranch">;

export class BranchChooser implements BranchSource {
  branches = $state.raw<BranchInfo[] | null>(null);
  busy = $state(false);
  error = $state<GitError | null>(null);

  constructor(
    private readonly transport: Transport,
    readonly project: ProjectId,
  ) {}

  async loadBranches(): Promise<void> {
    try {
      const reply = await this.transport.call({ method: "git.branches", params: { project: this.project } });
      this.branches = reply.data.branches;
    } catch (err) {
      this.error = { scope: "branch", message: `Could not list branches: ${message(err)}` };
    }
  }

  switchTo(branch: string): Promise<boolean> {
    return this.act(
      () => this.transport.call({ method: "git.switch", params: { project: this.project, branch } }),
      `Switched to branch ${branch}.`,
      (err) => `Could not switch to ${branch}. ${sentence(message(err))}`,
    );
  }

  createBranch(name: string): Promise<boolean> {
    return this.act(
      () => this.transport.call({ method: "git.create_branch", params: { project: this.project, name, switch: true } }),
      `Created branch ${name} and switched to it.`,
      (err) => `Could not create ${name}: ${message(err)}`,
    );
  }

  private async act(run: () => Promise<unknown>, done: string, fail: (err: unknown) => string): Promise<boolean> {
    if (this.busy) return false;
    this.busy = true;
    this.error = null;
    try {
      await run();
      announce(done);
      await this.loadBranches();
      return true;
    } catch (err) {
      this.error = { scope: "branch", message: fail(err) };
      return false;
    } finally {
      this.busy = false;
    }
  }
}
