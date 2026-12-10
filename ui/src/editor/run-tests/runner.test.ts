import { describe, expect, test } from "vitest";
import type { FoundTest } from "../highlight/protocol";
import { command, findRunner, type Read, shown, testsOf } from "./runner";

function files(map: Record<string, string>): Read {
  return async (path) => map[path] ?? null;
}

const t = (name: string, ...scopes: string[]): FoundTest => ({ name, scopes, line: 1 });

async function runs(map: Record<string, string>, path: string, target: Parameters<typeof command>[2]) {
  const runner = await findRunner(path, files(map));
  return runner && command(runner, path, target);
}

const WORKSPACE = '[workspace]\nmembers = ["crates/*"]\n';
const CORE = '[package]\nname = "ovra-core"\nversion = "0.1.0"\n\n[dependencies]\nname = "not this"\n';

describe("Rust", () => {
  test("a test in a module runs alone by its exact path, in its package", async () => {
    const map = { "Cargo.toml": WORKSPACE, "crates/core/Cargo.toml": CORE };
    expect(await runs(map, "crates/core/src/agents/term.rs", { test: t("opens", "tests") })).toEqual({
      cwd: "crates/core",
      run: ["cargo", "test", "-p", "ovra-core", "agents::term::tests::opens", "--", "--exact"],
    });
    expect(await runs(map, "crates/core/src/path/mod.rs", { file: true, tests: [] })).toEqual({
      cwd: "crates/core",
      run: ["cargo", "test", "-p", "ovra-core", "path::"],
    });
  });

  test("a root file's run names its tests; integration tests and bins name their target", async () => {
    const map = { "Cargo.toml": '[package]\nname = "app"\n' };
    const tests = [t("a", "tests"), t("b", "tests")];
    expect((await runs(map, "src/lib.rs", { file: true, tests }))?.run).toEqual([
      ..."cargo test -p app tests::a tests::b -- --exact".split(" "),
    ]);
    expect((await runs(map, "tests/api.rs", { test: t("lists") }))?.run).toEqual([
      ..."cargo test -p app --test api lists -- --exact".split(" "),
    ]);
    expect((await runs(map, "src/bin/tool.rs", { file: true, tests }))?.run).toEqual([
      ..."cargo test -p app --bin tool tests::a tests::b -- --exact".split(" "),
    ]);
    expect(await runs(map, "benches/speed.rs", { test: t("x") })).toBeNull();
  });

  test("nextest when the project shows it uses it", async () => {
    const pkg = { "Cargo.toml": '[package]\nname = "app"\n' };
    const head = async (more: Record<string, string>) =>
      (await runs({ ...pkg, ...more }, "src/a.rs", { test: t("x") }))?.run.slice(0, 3);
    expect(await head({})).toEqual(["cargo", "test", "-p"]);
    expect(await head({ ".config/nextest.toml": "" })).toEqual(["cargo", "nextest", "run"]);
    expect(await head({ ".ovra/check.json": '{"command": ["cargo", "nextest", "run"]}' })).toEqual([
      "cargo",
      "nextest",
      "run",
    ]);
    const just = "build:\n    cargo nextest list\n\ntest *args:\n    cargo nextest run {{args}}\n";
    expect(await head({ justfile: just })).toEqual(["cargo", "nextest", "run"]);
    expect(await head({ justfile: "test:\n    cargo test\nlint:\n    cargo nextest\n" })).toEqual([
      "cargo",
      "test",
      "-p",
    ]);
  });
});

describe("JavaScript", () => {
  test("Vitest and Jest from the nearest package.json that names one", async () => {
    const map = {
      "package.json": '{"devDependencies": {"jest": "1"}}',
      "ui/package.json": '{"devDependencies": {"vitest": "5"}}',
      "ui/src/x/package.json": '{"name": "inner"}',
    };
    expect(await runs(map, "ui/src/x/cart.test.ts", { test: t("adds (one)", "cart") })).toEqual({
      cwd: "ui",
      run: ["npx", "vitest", "run", "src/x/cart.test.ts", "-t", "^cart adds \\(one\\)$"],
    });
    expect(await runs(map, "lib/a.test.js", { file: true, tests: [] })).toEqual({
      cwd: "",
      run: ["npx", "jest", "lib/a.test.js"],
    });
    expect(await runs({}, "a.test.js", { file: true, tests: [] })).toBeNull();
  });
});

describe("Python, Go and Swift", () => {
  test("pytest by node id from the root, only for test files", async () => {
    expect(await runs({}, "tests/test_cart.py", { test: t("test_add", "TestCart") })).toEqual({
      cwd: "",
      run: ["python3", "-m", "pytest", "tests/test_cart.py::TestCart::test_add"],
    });
    expect(await runs({}, "cart.py", { test: t("test_add") })).toBeNull();
    expect(testsOf("cart.py", [t("test_add")])).toEqual([]);
    expect(testsOf("cart_test.py", [t("test_add")])).toHaveLength(1);
  });

  test("go test in the module, by the tests' names", async () => {
    const map = { "go.mod": "module x\n" };
    expect(await runs(map, "pkg/cart/cart_test.go", { test: t("TestAdd") })).toEqual({
      cwd: "",
      run: ["go", "test", "./pkg/cart", "-run", "^TestAdd$", "-v"],
    });
    expect((await runs(map, "cart_test.go", { file: true, tests: [t("TestA"), t("TestB")] }))?.run).toEqual([
      ..."go test . -run ^(TestA|TestB)$ -v".split(" "),
    ]);
    expect(testsOf("cart.go", [t("TestA")])).toEqual([]);
  });

  test("swift test by target, class and name", async () => {
    const map = { "Package.swift": "" };
    expect((await runs(map, "Tests/CartTests/CartTests.swift", { test: t("testAdd", "CartTests") }))?.run).toEqual([
      ..."swift test --filter CartTests.CartTests/testAdd".split(" "),
    ]);
    const tests = [t("testA", "A"), t("testB", "B")];
    expect((await runs(map, "Tests/CartTests/More.swift", { file: true, tests }))?.run).toEqual([
      ..."swift test --filter CartTests\\.(A|B)/".split(" "),
    ]);
    expect(await runs(map, "Sources/Cart/Cart.swift", { file: true, tests })).toBeNull();
  });
});

test("a command shows quoted as the person would type it", () => {
  expect(shown(["npx", "vitest", "run", "a.test.ts", "-t", "^it's one$"])).toBe(
    "npx vitest run a.test.ts -t '^it'\\''s one$'",
  );
});
