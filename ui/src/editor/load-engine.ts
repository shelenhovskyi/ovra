// The editor's CodeMirror part (engine.ts) is a chunk of its own, about a
// quarter of the window's script, loaded when a project opens rather than
// before the window shows. Code outside it asks here: `loadEngine` to wait
// for it, `engine` where a shown editor means it is loaded already.

export type Engine = typeof import("./engine");

let loading: Promise<Engine> | null = null;
let loaded: Engine | null = null;

/** The editor's CodeMirror part, loading it the first time. */
export function loadEngine(): Promise<Engine> {
  loading ??= import("./engine").then(
    (module) => (loaded = module),
    (err: unknown) => {
      // A failed load (a chunk that did not arrive) is tried again next time.
      loading = null;
      throw err;
    },
  );
  return loading;
}

/** The editor's CodeMirror part if it has loaded, else null. */
export function engine(): Engine | null {
  return loaded;
}
