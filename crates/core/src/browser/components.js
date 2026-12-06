// The page's component tree, read from what React, Vue and Svelte keep on
// its DOM nodes: one line per component, indented by depth, with its props
// and the file it came from where the framework keeps it (dev builds; React
// 18 and older). The page controls all of it: every node is read in a
// try, seen once, and the walk stops after a budget of nodes.
// The caller appends `return components(query, depth);`.
// biome-ignore lint/correctness/noUnusedVariables: the caller appends the call.
function components(query, maxDepth) {
  const MAX_LINES = 500;
  const LINE = 200;
  let budget = 20000;
  const seen = new WeakSet();
  const lines = [];
  const kinds = new Set();
  const want = typeof query === "string" ? query.toLowerCase() : "";
  const cut = (text, n) => (text.length > n ? `${text.slice(0, n - 1)}...` : text);
  const text = (value) => (typeof value === "string" ? value : "");
  // A node not seen yet, while the budget lasts.
  const fresh = (node) => {
    if (!node || (typeof node !== "object" && typeof node !== "function") || budget <= 0) return false;
    if (seen.has(node)) return false;
    seen.add(node);
    budget -= 1;
    return true;
  };
  const read = (get) => {
    try {
      return get();
    } catch {
      return undefined;
    }
  };
  const short = (value) => {
    let shown;
    try {
      if (typeof value === "function") shown = `fn ${text(value.name)}`.trim();
      else if (value && typeof value === "object") {
        shown = Array.isArray(value) ? `[${value.length}]` : `{${Object.keys(value).slice(0, 5).join(", ")}}`;
      } else shown = JSON.stringify(value);
    } catch {
      shown = "?";
    }
    return cut(String(shown), 40);
  };
  const propsOf = (props) => {
    try {
      if (!props || typeof props !== "object") return "";
      const keys = Object.keys(props)
        .filter((k) => k !== "children")
        .slice(0, 8);
      const shown = keys.map((k) => `${k}: ${short(read(() => props[k]))}`);
      return keys.length ? ` {${shown.join(", ")}}` : "";
    } catch {
      return " {?}";
    }
  };
  const add = (depth, rawName, props, place, path) => {
    const name = cut(text(rawName), 80);
    if (lines.length >= MAX_LINES || !name) return;
    if (want && !name.toLowerCase().includes(want)) return;
    const head = want ? [...path, name].join(" > ") : `${"  ".repeat(depth)}${name}`;
    const at = text(place) ? ` (${cut(place, 120)})` : "";
    lines.push(cut(`${head}${at}${propsOf(props)}`, LINE));
  };
  const all = [...document.querySelectorAll("*")];
  const keyOf = (node, prefix) => read(() => Object.keys(node).find((k) => k.startsWith(prefix)));

  // React: fibers hang off DOM nodes; walk from each root fiber.
  const reactRoots = new Set();
  for (const el of all) {
    const key = keyOf(el, "__reactFiber$") || keyOf(el, "__reactInternalInstance$");
    if (!key) continue;
    let fiber = read(() => el[key]);
    const up = new WeakSet();
    for (let parent = read(() => fiber.return); parent && !up.has(parent); parent = read(() => parent.return)) {
      up.add(parent);
      fiber = parent;
    }
    if (fiber) reactRoots.add(fiber);
  }
  const reactName = (type, hops = 0) => {
    if (!type || typeof type === "string" || hops > 5) return "";
    const named = read(() => type.displayName);
    if (typeof named === "string" && named) return named;
    if (typeof type === "function") return text(read(() => type.name)) || "Anonymous";
    return reactName(read(() => type.render) || read(() => type.type), hops + 1);
  };
  for (const root of reactRoots) {
    kinds.add("react");
    const stack = [[root, -1, []]];
    while (stack.length && lines.length < MAX_LINES && budget > 0) {
      const [fiber, depth, path] = stack.pop();
      if (!fresh(fiber)) continue;
      const name = reactName(read(() => fiber.type));
      let next = depth;
      let nextPath = path;
      if (name) {
        next = depth + 1;
        const source = read(() => fiber._debugSource);
        const place = source ? `${text(read(() => source.fileName))}:${read(() => source.lineNumber)}` : "";
        if (next <= maxDepth)
          add(
            next,
            name,
            read(() => fiber.memoizedProps),
            place,
            path,
          );
        nextPath = [...path, name];
      }
      if (next >= maxDepth) continue;
      const children = [];
      const listed = new Set();
      for (let child = read(() => fiber.child); child && children.length < budget; child = read(() => child.sibling)) {
        if (seen.has(child) || listed.has(child)) break;
        listed.add(child);
        children.push(child);
      }
      for (const child of children.reverse()) stack.push([child, next, nextPath]);
    }
  }

  // Vue 3: the app on its mount element, then each instance's subtree.
  const vueName = (type) => {
    const file = text(read(() => type.__file))
      .split("/")
      .pop()
      .replace(/\.vue$/, "");
    return text(read(() => type.name)) || text(read(() => type.__name)) || file || "Anonymous";
  };
  for (const el of all) {
    const instance = read(() => el.__vue_app__._instance);
    if (!instance) continue;
    kinds.add("vue");
    const stack = [[read(() => instance.vnode), -1, []]];
    while (stack.length && lines.length < MAX_LINES && budget > 0) {
      const [vnode, depth, path] = stack.pop();
      if (!fresh(vnode)) continue;
      let next = depth;
      let nextPath = path;
      const inner = [];
      const component = read(() => vnode.component);
      if (component) {
        const type = read(() => component.type);
        const name = vueName(type);
        next = depth + 1;
        if (next <= maxDepth)
          add(
            next,
            name,
            read(() => component.props),
            read(() => type.__file),
            path,
          );
        nextPath = [...path, name];
        inner.push(read(() => component.subTree));
      } else {
        const children = read(() => vnode.children);
        if (Array.isArray(children)) inner.push(...children.slice(0, budget));
      }
      const branch = read(() => vnode.suspense.activeBranch);
      if (branch) inner.push(branch);
      if (next < maxDepth) for (const child of inner.reverse()) stack.push([child, next, nextPath]);
    }
  }
  // Vue 2: the root instance on its element.
  for (const el of all) {
    const vm = read(() => el.__vue__);
    if (!vm || read(() => vm.$parent)) continue;
    kinds.add("vue");
    const stack = [[vm, 0, []]];
    while (stack.length && lines.length < MAX_LINES && budget > 0) {
      const [inst, depth, path] = stack.pop();
      if (!fresh(inst)) continue;
      const options = read(() => inst.$options) || {};
      const name =
        text(read(() => options.name)) ||
        text(read(() => options._componentTag)) ||
        (depth === 0 ? "Root" : "Anonymous");
      add(
        depth,
        name,
        read(() => inst.$props),
        read(() => options.__file),
        path,
      );
      const children = read(() => inst.$children);
      if (depth < maxDepth && Array.isArray(children)) {
        for (const child of children.slice(0, budget).reverse()) stack.push([child, depth + 1, [...path, name]]);
      }
    }
  }

  // Svelte (dev builds): each element names the file that made it; a new
  // file under an element of another file is a component.
  const svelteFile = (el) => text(read(() => el.__svelte_meta.loc.file));
  if (all.some(svelteFile)) {
    kinds.add("svelte");
    const stack = [[document.documentElement, -1, "", []]];
    while (stack.length && lines.length < MAX_LINES && budget > 0) {
      const [el, depth, file, path] = stack.pop();
      budget -= 1;
      const own = svelteFile(el);
      let next = depth;
      let nextFile = file;
      let nextPath = path;
      if (own && own !== file) {
        const name = own
          .split("/")
          .pop()
          .replace(/\.svelte$/, "");
        next = depth + 1;
        if (next <= maxDepth) add(next, name, null, `${own}:${read(() => el.__svelte_meta.loc.line)}`, path);
        nextFile = own;
        nextPath = [...path, name];
      } else if (own) nextFile = own;
      if (next < maxDepth) {
        for (const child of [...el.children].reverse()) stack.push([child, next, nextFile, nextPath]);
      }
    }
  }

  if (!kinds.size) {
    return "No React, Vue or Svelte components found (Svelte shows them only in dev builds).";
  }
  const found = lines.length ? lines.join("\n") : `No component matches ${JSON.stringify(cut(want, 100))}.`;
  const end = lines.length >= MAX_LINES || budget <= 0 ? "\n(cut: too many components)" : "";
  return `${[...kinds].join(", ")}\n${found}${end}`;
}
