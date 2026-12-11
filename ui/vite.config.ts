import { svelte } from "@sveltejs/vite-plugin-svelte";
import type { Plugin } from "vite";
import { configDefaults, defineConfig } from "vitest/config";
import { BaseSequencer, type TestSpecification } from "vitest/node";

/**
 * Files run in the order of their paths, the same on every machine and run:
 * files that share modules (see `test.pool`) see the same state before them.
 */
class PathOrder extends BaseSequencer {
  override async sort(files: TestSpecification[]): Promise<TestSpecification[]> {
    return [...files].sort((a, b) => (a.moduleId < b.moduleId ? -1 : a.moduleId > b.moduleId ? 1 : 0));
  }
}

/** Test files that run each in modules of their own (see `test.pool` below). */
const ISOLATED = [
  // vi.mock replaces a module for the whole file.
  "src/terminal/Terminals.test.ts",
  "src/lib/transport.tauri.test.ts",
  "src/viewers/PdfView.svelte.test.ts",
  "src/viewers/QuickLook.test.ts",
  // Key and command registries, filled as modules load.
  "src/keys/context-keys.test.ts",
  "src/settings/Settings.test.ts",
  // The new windows load their areas, which register their keys.
  "src/shell/BoardShell.test.ts",
  "src/shell/ListShell.test.ts",
  // Caches and remembered state of the whole window.
  "src/palette/files.test.ts",
  "src/palette/Palette.test.ts",
  "src/editor/open-files.test.ts",
  "src/editor/groups.test.ts",
  "src/agents/FirstSteps.svelte.test.ts",
  "src/agents/FirstSteps.ended.svelte.test.ts",
];

// The desktop window freezes Object.prototype (Tauri's `freezePrototype`), and
// xterm 6 assigns `toString` on a plain object at load, which then throws and
// leaves the window blank. Defining the property instead is equivalent and
// allowed. The build fails if the statement is gone, so an xterm update cannot
// silently drop or outgrow the fix; the e2e suite runs frozen to catch others.
function xtermUnderFrozenPrototype(): Plugin {
  const from = "o.toString=s;";
  const to = 'Object.defineProperty(o,"toString",{value:s,writable:!0,enumerable:!0,configurable:!0});';
  return {
    name: "ovra:xterm-frozen-prototype",
    enforce: "pre",
    transform(code, id) {
      if (!id.includes("/@xterm/xterm/lib/xterm.mjs")) return;
      if (!code.includes(from))
        this.error(`@xterm/xterm no longer contains \`${from}\`; recheck it under a frozen prototype`);
      return { code: code.replace(from, to), map: null };
    },
  };
}

// Mermaid (viewers/mermaid.ts) and the libraries it loads assign
// `toString`, `valueOf` and the like on plain objects (dayjs at load, d3 and
// the diagram kinds as they draw, cytoscape through Object.assign), which
// throws under the frozen prototype as xterm's did. In those packages each
// such `a.name = b` becomes a call that assigns, and defines the property on
// `a` itself only where the assignment fails (Object.assign the same, key by
// key): the same result, and Object.prototype stays frozen. One difference:
// an assignment that would throw for another reason (a frozen object, an own
// read-only property) now does nothing instead. The e2e suite
// draws diagrams under a frozen prototype (specs/mermaid.spec.ts).
const FROZEN_NAMES = [
  "toString",
  "valueOf",
  "toLocaleString",
  "constructor",
  "hasOwnProperty",
  "isPrototypeOf",
  "propertyIsEnumerable",
];
const MERMAID_PACKAGES =
  /\/node_modules\/\.pnpm\/(mermaid|@mermaid-js|dayjs|d3|dagre-d3-es|cytoscape|khroma|katex|lodash-es|es-toolkit|roughjs|marked|stylis|@iconify|@upsetjs|chevrotain|@chevrotain|langium|internmap|delaunator|robust-predicates|cose-base|layout-base)[^/]*\/node_modules\//;
const SET_HELPER =
  "\nfunction __ovraSet(o,k,v){try{o[k]=v}catch(e){if(!(e instanceof TypeError))throw e}" +
  "if(o[k]!==v&&!Object.prototype.hasOwnProperty.call(o,k))Object.defineProperty(o,k,{value:v,writable:true,enumerable:true,configurable:true});return v}" +
  "\nfunction __ovraAssign(t){if(t==null)throw new TypeError('Cannot convert undefined or null to object');t=Object(t);" +
  "for(var i=1;i<arguments.length;i++){var s=arguments[i];if(s==null)continue;s=Object(s);" +
  "for(var k of Reflect.ownKeys(s))if(Object.prototype.propertyIsEnumerable.call(s,k))__ovraSet(t,k,s[k])}return t}\n";

type Node = { type: string; start: number; end: number; [key: string]: unknown };

function mermaidUnderFrozenPrototype(): Plugin {
  const names = new Set(FROZEN_NAMES);
  const quick = new RegExp(`\\.(${FROZEN_NAMES.join("|")})\\s*=(?!=)|Object\\.assign\\b`);
  return {
    name: "ovra:mermaid-frozen-prototype",
    transform(code, id) {
      if (!MERMAID_PACKAGES.test(id) || !/\.[cm]?js$/.test(id.split("?")[0] ?? "") || !quick.test(code)) return;
      const edits: { at: number; end: number; text: string }[] = [];
      const visit = (node: unknown): void => {
        if (Array.isArray(node)) {
          node.forEach(visit);
          return;
        }
        if (!node || typeof node !== "object" || typeof (node as Node).type !== "string") return;
        const n = node as Node;
        const target = n.object as Node | undefined;
        const key = n.property as Node | undefined;
        if (
          n.type === "MemberExpression" &&
          !n.computed &&
          target?.type === "Identifier" &&
          target.name === "Object" &&
          key?.type === "Identifier" &&
          key.name === "assign"
        ) {
          edits.push({ at: n.start, end: n.end, text: "__ovraAssign" });
          return;
        }
        const left = n.left as Node | undefined;
        const property = left?.property as Node | undefined;
        if (
          n.type === "AssignmentExpression" &&
          n.operator === "=" &&
          left?.type === "MemberExpression" &&
          !left.computed &&
          property?.type === "Identifier" &&
          names.has(property.name as string)
        ) {
          const object = left.object as Node;
          const value = n.right as Node;
          // Each part keeps parentheses of its own, so a comma expression stays one argument.
          edits.push({ at: n.start, end: object.start, text: "__ovraSet((" });
          edits.push({ at: object.end, end: value.start, text: `),${JSON.stringify(property.name)},(` });
          edits.push({ at: value.end, end: n.end, text: "))" });
        }
        for (const key of Object.keys(n)) if (key !== "type") visit(n[key]);
      };
      visit(this.parse(code));
      if (edits.length === 0) return;
      let out = code;
      for (const edit of edits.sort((a, b) => b.at - a.at))
        out = out.slice(0, edit.at) + edit.text + out.slice(edit.end);
      return { code: out + SET_HELPER, map: null };
    },
  };
}

// Component tests compile components without the compiler's dev
// instrumentation (source locations, ownership and binding warnings), as the
// shipped build does; Svelte's runtime still runs its dev checks. Only in
// tests, templates are built with DOM calls instead of innerHTML (the shipped
// build keeps innerHTML), which jsdom would parse anew in every test file. The DOM is the same either way; both cut about a
// sixth of the suite's CPU time.
const testCompilerOptions = { dev: false, fragments: "tree" } as const;

export default defineConfig({
  plugins: [
    svelte(process.env.VITEST ? { compilerOptions: testCompilerOptions } : {}),
    xtermUnderFrozenPrototype(),
    mermaidUnderFrozenPrototype(),
  ],
  // Pre-bundled dependencies skip plugin transforms, so the dev server would
  // serve xterm unfixed; Mermaid is fixed while it is pre-bundled.
  optimizeDeps: { exclude: ["@xterm/xterm"], rolldownOptions: { plugins: [mermaidUnderFrozenPrototype()] } },
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  // Three pages: the desktop app, its menu-bar panel (`tray.html`,
  // app/src/tray_panel.rs) and the phone app (`mobile.html`, served by the
  // phone listener, ADR 0014). They share chunks only where they import alike.
  build: {
    target: "es2022",
    rollupOptions: { input: { main: "index.html", mobile: "mobile.html", tray: "tray.html" } },
  },
  // Vitest runs in Node; without the browser condition Svelte resolves to its
  // server build and component tests cannot call mount().
  resolve: process.env.VITEST ? { conditions: ["browser"] } : undefined,
  // In tests, Node loads Svelte's runtime itself instead of Vitest's module
  // runner, which makes every read of the runtime's shared state a getter call:
  // about a sixth less CPU time. Node then needs the browser condition too
  // (`test.execArgv`), for Svelte's client build and `esm-env`'s BROWSER and
  // DEV as Vite sets them.
  ssr: process.env.VITEST ? { external: ["svelte"] } : undefined,
  test: {
    environment: "jsdom",
    // One worker, and the files share one jsdom and one set of modules: about a
    // quarter less CPU time than a module context per file (pool vmThreads),
    // whose global lookups are slow, at the same wall time. Each test's CPU
    // time counts toward the budget, and a second worker only adds contention.
    // A file that needs modules of its own (vi.mock) or checks state a module
    // keeps for the whole window (registries, caches, remembered hints) goes in
    // ISOLATED; a test that passes alone but fails in the full run belongs there.
    pool: "threads",
    isolate: false,
    maxWorkers: 1,
    sequence: { sequencer: PathOrder },
    projects: [
      { extends: true, test: { name: "shared", exclude: [...configDefaults.exclude, ...ISOLATED] } },
      { extends: true, test: { name: "isolated", include: ISOLATED, pool: "vmThreads", isolate: true } },
    ],
    // For Svelte's runtime, which Node loads (see `ssr` above).
    execArgv: ["--conditions=browser"],
    setupFiles: ["src/test-setup.ts"],
    runner: "src/test-runner.ts",
    // Hard per-test limit; budgets are in scripts/test-budgets.json.
    testTimeout: 1000,
    reporters: ["default", ["json", { outputFile: "test-results/vitest.json" }]],
  },
});
