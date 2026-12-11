import { describe, expect, it } from "vitest";
import type { Transport } from "../lib/transport";
import { findIcon, ProjectIcons, pickFromSet, pictureOf } from "./project-icon.svelte";

/** A repository as folder -> names, with every file readable as "pic:<path>". */
function repo(tree: Record<string, string[]>) {
  const read: string[] = [];
  return {
    read,
    list: async (path: string) => tree[path] ?? null,
    reader: async (path: string) => {
      read.push(path);
      return `pic:${path}`;
    },
  };
}

describe("finding a project's own icon", () => {
  it.each([
    [
      "a native Apple app, beside its .xcodeproj",
      {
        "": ["Spark.xcodeproj", "Spark"],
        "Spark/Assets.xcassets/AppIcon.appiconset": ["Contents.json", "icon-1024.png"],
      },
      "Spark/Assets.xcassets/AppIcon.appiconset/icon-1024.png",
    ],
    [
      "a Flutter app (iOS first)",
      {
        "": ["ios", "android", "web"],
        "ios/Runner/Assets.xcassets/AppIcon.appiconset": [
          "Icon-App-20x20@1x.png",
          "Icon-App-60x60@3x.png",
          "Icon-App-1024x1024@1x.png",
        ],
        "web/icons": ["Icon-192.png"],
      },
      "ios/Runner/Assets.xcassets/AppIcon.appiconset/Icon-App-60x60@3x.png",
    ],
    [
      "an Android app",
      { "": ["app"], "app/src/main/res/mipmap-xxxhdpi": ["ic_launcher_round.png", "ic_launcher.png"] },
      "app/src/main/res/mipmap-xxxhdpi/ic_launcher.png",
    ],
    [
      "a Tauri app",
      { "": ["src-tauri"], "src-tauri/icons": ["32x32.png", "128x128.png"] },
      "src-tauri/icons/128x128.png",
    ],
    [
      "a web app's own favicon before its logo",
      { "": ["public"], public: ["logo.png", "favicon.svg", "robots.txt"] },
      "public/favicon.svg",
    ],
    ["a logo at the root", { "": ["README.md", "logo.png"] }, "logo.png"],
  ])("%s", async (_, tree, from) => {
    const r = repo(tree);
    expect(await findIcon(r.list, r.reader)).toEqual({ src: `pic:${from}`, from });
  });

  it("answers null for a project with none, reading no file", async () => {
    const r = repo({ "": ["src", "README.md"], src: ["main.rs"] });
    expect(await findIcon(r.list, r.reader)).toBeNull();
    expect(r.read).toEqual([]);
  });

  it("goes on to the next place when a picture cannot be read", async () => {
    const tree = { "": ["public", "icon.png"], public: ["favicon.svg"] };
    const r = repo(tree);
    const reader = async (path: string) => (path.startsWith("public/") ? null : r.reader(path));
    expect(await findIcon(r.list, reader)).toEqual({ src: "pic:icon.png", from: "icon.png" });
  });

  it("takes from an icon set the largest size up to 256 px, else the first picture", () => {
    expect(pickFromSet(["a-40.png", "a-180.png", "a-1024.png", "Contents.json"])).toBe("a-180.png");
    expect(pickFromSet(["AppIcon.png", "Contents.json"])).toBe("AppIcon.png");
    expect(pickFromSet(["Contents.json"])).toBeUndefined();
  });

  it("turns pictures, and only pictures, into addresses", () => {
    expect(pictureOf("a.png", { kind: "binary", mime: "image/png", base64: "AAA" })).toBe("data:image/png;base64,AAA");
    expect(pictureOf("a.svg", { kind: "text", text: '<svg viewBox="0 0 1 1"/>' })).toMatch(/^data:image\/svg\+xml/);
    expect(pictureOf("a.svg", { kind: "text", text: "not a picture" })).toBeNull();
    expect(pictureOf("a.png", { kind: "too_large" })).toBeNull();
    expect(pictureOf("a.bin", { kind: "binary", mime: "application/octet-stream", base64: "AAA" })).toBeNull();
  });
});

/** A transport for a project whose only icon is public/favicon.png; counts the listings. */
function transport() {
  const calls = { list: 0 };
  const call = async (req: { method: string; params: { path: string } }) => {
    if (req.method === "fs.list_dir") {
      calls.list++;
      const entries = req.params.path === "" ? ["public"] : req.params.path === "public" ? ["favicon.png"] : null;
      if (!entries) throw new Error("not_found");
      return { data: { path: req.params.path, entries: entries.map((name) => ({ name, kind: "file" })) } };
    }
    return { data: { path: req.params.path, body: { kind: "binary", mime: "image/png", base64: "QQ==" } } };
  };
  return { calls, t: { call } as unknown as Transport };
}

describe("project icons", () => {
  const fit = async (src: string) => `small:${src}`;

  it("draws the found icon, searches again only after a day, and keeps it across reloads", async () => {
    let now = 1_000;
    const store = new Map<string, string>();
    const storage = {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, v: string) => store.set(k, v),
    };
    const icons = new ProjectIcons({ store: storage as unknown as Storage, now: () => now, fit });
    const { calls, t } = transport();
    await icons.look(t, "p1");
    expect(icons.drawn("p1")).toEqual({ src: "small:data:image/png;base64,QQ==" });
    const after = calls.list;
    await icons.look(t, "p1");
    expect(calls.list).toBe(after);
    now += 25 * 60 * 60 * 1000;
    await icons.look(t, "p1");
    expect(calls.list).toBeGreaterThan(after);
    expect(new ProjectIcons({ store: storage as unknown as Storage, fit }).drawn("p1")).toEqual(icons.drawn("p1"));
  });

  it("puts the person's choice over the found icon, and goes back to it on null", async () => {
    const icons = new ProjectIcons({ store: null, fit });
    await icons.look(transport().t, "p1");
    icons.choose("p1", { kind: "symbol", symbol: "bug" });
    expect(icons.drawn("p1")).toEqual({ symbol: "bug" });
    icons.choose("p1", { kind: "letters" });
    expect(icons.drawn("p1")).toBeNull();
    icons.choose("p1", null);
    expect(icons.drawn("p1")).toEqual({ src: "small:data:image/png;base64,QQ==" });
    expect(icons.found("p1")).toBe("small:data:image/png;base64,QQ==");
  });
});
