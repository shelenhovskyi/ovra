// Which command runs a test the editor found (docs/specs/editor-tests.md):
// the runner comes from the project's files above the test's file, the
// nearest first, and the command is a program and its words, no shell, so a
// test's name never becomes shell syntax. Pure but for `read`.

import type { FoundTest } from "../highlight/protocol";

/** A project file's text, by its project-relative path; null when there is none. */
export type Read = (path: string) => Promise<string | null>;

/** A test, or every test of the file (`tests` is the file's, for runners that need their names). */
export type Target = { test: FoundTest } | { file: true; tests: readonly FoundTest[] };

/** What runs: the program and its words, in the project-relative folder `cwd` ("" is the root). */
export type Command = { cwd: string; run: string[] };

export type Runner =
  | { kind: "cargo"; dir: string; name: string; nextest: boolean }
  | { kind: "vitest" | "jest"; dir: string }
  | { kind: "go"; dir: string }
  | { kind: "swift"; dir: string }
  | { kind: "pytest" };

function base(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}

/** The folders that hold `path`, the nearest first, ending with the root (""). */
function folders(path: string): string[] {
  const parts = path.split("/").slice(0, -1);
  return parts.map((_, i) => parts.slice(0, parts.length - i).join("/")).concat("");
}

function join(dir: string, name: string): string {
  return dir ? `${dir}/${name}` : name;
}

/** `path` from inside `dir`. */
function inside(dir: string, path: string): string {
  return dir ? path.slice(dir.length + 1) : path;
}

/** Whether pytest collects the file `name`. */
function pytestFile(name: string): boolean {
  return /^test_.*\.py$|_test\.py$/.test(name);
}

/** The tests of `found` that the runner of `path` would collect: pytest's and Go's only in their test files. */
export function testsOf(path: string, found: readonly FoundTest[]): FoundTest[] {
  const name = base(path);
  if (name.endsWith(".py") && !pytestFile(name)) return [];
  if (name.endsWith(".go") && !name.endsWith("_test.go")) return [];
  return [...found];
}

/** The `[package]` name of a Cargo.toml, or null for a workspace-only one. */
function cargoPackage(text: string): string | null {
  let inPackage = false;
  for (const line of text.split("\n")) {
    const trimmed = line.trim();
    if (trimmed.startsWith("[")) inPackage = trimmed === "[package]";
    const name = inPackage ? /^name\s*=\s*"([^"]+)"/.exec(trimmed)?.[1] : undefined;
    if (name) return name;
  }
  return null;
}

/** Whether the project shows it uses nextest: its config, its check's command or its justfile's `test` recipe. */
async function usesNextest(read: Read, dir: string): Promise<boolean> {
  for (const config of [join(dir, ".config/nextest.toml"), ".config/nextest.toml"]) {
    if ((await read(config)) !== null) return true;
  }
  if ((await read(".ovra/check.json"))?.includes("nextest")) return true;
  for (const name of ["justfile", "Justfile", ".justfile"]) {
    const text = await read(name);
    if (text !== null) return recipe(text, "test").includes("nextest");
  }
  return false;
}

/** The lines of a justfile's recipe `name`, its header too; "" when it has none. */
function recipe(text: string, name: string): string {
  const lines = text.split("\n");
  const start = lines.findIndex((l) => new RegExp(`^@?${name}\\b[^:=]*:(?!=)`).test(l));
  if (start < 0) return "";
  const end = lines.findIndex((l, i) => i > start && l.trim() !== "" && !/^\s/.test(l));
  return lines.slice(start, end < 0 ? undefined : end).join("\n");
}

function names(json: string): string[] {
  try {
    const parsed = JSON.parse(json) as Record<string, unknown>;
    return ["dependencies", "devDependencies"].flatMap((key) => Object.keys((parsed[key] as object | null) ?? {}));
  } catch {
    return [];
  }
}

/** The runner for `path`, from the nearest project file above it; null when none runs it. */
export async function findRunner(path: string, read: Read): Promise<Runner | null> {
  const ext = base(path).split(".").pop() ?? "";
  if (ext === "py") return pytestFile(base(path)) ? { kind: "pytest" } : null;
  for (const dir of folders(path)) {
    if (ext === "rs") {
      const text = await read(join(dir, "Cargo.toml"));
      const name = text === null ? null : cargoPackage(text);
      if (name) return { kind: "cargo", dir, name, nextest: await usesNextest(read, dir) };
    } else if (["js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx"].includes(ext)) {
      const text = await read(join(dir, "package.json"));
      const deps = text === null ? [] : names(text);
      if (deps.includes("vitest")) return { kind: "vitest", dir };
      if (deps.includes("jest")) return { kind: "jest", dir };
    } else if (ext === "go") {
      if ((await read(join(dir, "go.mod"))) !== null) return { kind: "go", dir };
    } else if (ext === "swift") {
      if ((await read(join(dir, "Package.swift"))) !== null) return { kind: "swift", dir };
    } else return null;
  }
  return null;
}

/** `text` as a regular expression that matches only itself. */
function literal(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function full(test: FoundTest, separator: string): string {
  return [...test.scopes, test.name].join(separator);
}

/** The command that runs `target` of the file `path` with `runner`; null when it cannot. */
export function command(runner: Runner, path: string, target: Target): Command | null {
  const tests = "test" in target ? [target.test] : target.tests;
  switch (runner.kind) {
    case "cargo":
      return cargo(runner, path, target);
    case "vitest":
    case "jest": {
      const file = inside(runner.dir, path);
      const run = runner.kind === "vitest" ? ["npx", "vitest", "run", file] : ["npx", "jest", file];
      if ("test" in target) run.push("-t", `^${literal(full(target.test, " "))}$`);
      return { cwd: runner.dir, run };
    }
    case "go": {
      if (tests.length === 0) return null;
      const folder = inside(runner.dir, path).split("/").slice(0, -1).join("/");
      const names = tests.map((t) => t.name);
      const pattern = names.length === 1 ? names[0] : `(${names.join("|")})`;
      return { cwd: runner.dir, run: ["go", "test", folder ? `./${folder}` : ".", "-run", `^${pattern}$`, "-v"] };
    }
    case "swift": {
      const [top, module] = inside(runner.dir, path).split("/");
      const classes = [...new Set(tests.map((t) => t.scopes.at(-1)).filter((c) => c !== undefined))];
      if (top !== "Tests" || !module || classes.length === 0) return null;
      const filter =
        "test" in target
          ? `${module}.${classes[0]}/${target.test.name}`
          : `${module}\\.(${classes.map(literal).join("|")})/`;
      return { cwd: runner.dir, run: ["swift", "test", "--filter", filter] };
    }
    case "pytest": {
      const id = "test" in target ? [path, ...target.test.scopes, target.test.name].join("::") : path;
      return { cwd: "", run: ["python3", "-m", "pytest", id] };
    }
  }
}

function cargo(runner: Extract<Runner, { kind: "cargo" }>, path: string, target: Target): Command | null {
  const parts = inside(runner.dir, path).replace(/\.rs$/, "").split("/");
  const last = parts.at(-1) ?? "";
  let only: string[];
  let modules: string[];
  if (parts[0] === "src" && parts[1] === "bin" && parts.length === 3) {
    only = ["--bin", last];
    modules = [];
  } else if (parts[0] === "src") {
    only = [];
    modules = parts.slice(1);
    if (modules.at(-1) === "mod") modules.pop();
    if (modules.length === 1 && (modules[0] === "lib" || modules[0] === "main")) modules = [];
  } else if (parts[0] === "tests" && parts.length === 2) {
    only = ["--test", last];
    modules = [];
  } else return null;
  const head = runner.nextest ? ["cargo", "nextest", "run"] : ["cargo", "test"];
  const run = [...head, "-p", runner.name, ...only];
  const path_ = (test: FoundTest) => [...modules, ...test.scopes, test.name].join("::");
  if ("test" in target) run.push(path_(target.test), "--", "--exact");
  else if (modules.length > 0) run.push(`${modules.join("::")}::`);
  else if (target.tests.length > 0) run.push(...target.tests.map(path_), "--", "--exact");
  return { cwd: runner.dir, run };
}

/** A command as the person would type it, for the terminal's tab. */
export function shown(run: readonly string[]): string {
  return run.map((word) => (/^[\w./:=@%^+-]+$/.test(word) ? word : `'${word.replace(/'/g, "'\\''")}'`)).join(" ");
}
