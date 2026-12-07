// The page's component tree, read from what React, Vue and Svelte keep on
// its DOM nodes: one line per component, indented by depth, with its props
// and the file it came from where the framework keeps it (dev builds; React
// 18 and older). The page controls all of it: every read is in a try, every
// node taken costs one of a fixed budget, and the answer stays under the
// caller's cut once escaped as JSON; a getter that never ends is left to
// the caller's timeout.
// The caller appends `return components(query, depth);`.
// biome-ignore lint/correctness/noUnusedVariables: the caller appends the call.
function components(query, maxDepth) {
  // Bytes of the answer as JSON, under the caller's 50,000.
  const MAX_BYTES = 45000;
  const LINE = 200;
  let budget = 20000;
  let climb = 20000;
  let bytes = 0;
  let full = false;
  const seen = new WeakSet();
  const lines = [];
  const kinds = new Set();
  const want = typeof query === "string" ? query.toLowerCase() : "";
  // Cut to n units, never between the halves of a pair.
  const cut = (text, n) => {
    if (text.length <= n) return text;
    let end = n - 3;
    const last = text.charCodeAt(end - 1);
    if (last >= 0xd800 && last < 0xdc00) end -= 1;
    return `${text.slice(0, end)}...`;
  };
  // What a line costs as UTF-8 inside a JSON string.
  const cost = (line) => {
    let n = 0;
    for (let i = 0; i < line.length; i++) {
      const c = line.charCodeAt(i);
      if (c === 34 || c === 92) n += 2;
      else if (c < 0x80) n += 1;
      else if (c < 0x800 || (c >= 0xd800 && c < 0xe000)) n += 2;
      else n += 3;
    }
    return n;
  };
  const text = (value) => (typeof value === "string" ? value : "");
  const number = (value) => (typeof value === "number" ? String(value) : "");
  const isNode = (value) => value !== null && (typeof value === "object" || typeof value === "function");
  const read = (get) => {
    try {
      return get();
    } catch {
      return undefined;
    }
  };
  // Takes one of the budget: false once it is spent.
  const spend = () => {
    if (budget <= 0) return false;
    budget -= 1;
    return true;
  };
  const push = (stack, item) => {
    if (isNode(item[0]) && !seen.has(item[0]) && spend()) stack.push(item);
  };
  // Not seen before: marks it seen.
  const fresh = (node) => {
    if (!isNode(node) || seen.has(node)) return false;
    seen.add(node);
    return true;
  };
  const going = () => !full && budget > 0;
  const short = (value) => {
    let shown;
    try {
      if (typeof value === "function") shown = `fn ${text(value.name)}`.trim();
      else if (isNode(value)) {
        shown = Array.isArray(value) ? `[${value.length}]` : `{${Object.keys(value).slice(0, 5).join(", ")}}`;
      } else shown = JSON.stringify(value);
    } catch {
      shown = "?";
    }
    return cut(text(shown) || "?", 40);
  };
  const propsOf = (props) => {
    try {
      if (!isNode(props)) return "";
      const keys = Object.keys(props)
        .filter((k) => k !== "children")
        .slice(0, 8);
      const shown = keys.map((k) => `${cut(k, 30)}: ${short(read(() => props[k]))}`);
      return keys.length ? ` {${shown.join(", ")}}` : "";
    } catch {
      return " {?}";
    }
  };
  const add = (depth, rawName, props, place, path) => {
    const name = cut(text(rawName), 80);
    if (full || !name) return;
    if (want && !name.toLowerCase().includes(want)) return;
    // The match and its nearest parents are what matter: cut from the left.
    let head = `${"  ".repeat(Math.min(depth, 20))}${name}`;
    if (want) {
      head = [...path, name].join(" > ");
      if (head.length > 120) head = `...${head.slice(head.length - 117)}`;
    }
    const at = text(place) ? ` (${cut(place, 120)})` : "";
    // Control characters would cost six bytes each as JSON: spaces instead.
    // biome-ignore lint/suspicious/noControlCharactersInRegex: they are what it removes.
    const raw = `${head}${at}${propsOf(props)}`.replace(/[\u0000-\u001f\u007f]/g, " ");
    // Well formed before it is costed: a lone half becomes 3 bytes.
    const line = cut(raw, LINE).toWellFormed();
    const size = cost(line) + 2;
    if (bytes + size > MAX_BYTES) {
      full = true;
      return;
    }
    bytes += size;
    lines.push(line);
  };
  const all = read(() => [...document.querySelectorAll("*")]) || [];
  const children = (el) => read(() => [...el.children]) || [];
  const keyOf = (node, prefix) => read(() => Object.keys(node).find((k) => k.startsWith(prefix)));

  // React: fibers hang off DOM nodes; climb to each root fiber once.
  const climbed = new WeakSet();
  const reactRoots = new Set();
  for (const el of all) {
    if (!going()) break;
    const key = keyOf(el, "__reactFiber$") || keyOf(el, "__reactInternalInstance$");
    let fiber = key ? read(() => el[key]) : undefined;
    while (isNode(fiber) && !climbed.has(fiber) && climb > 0) {
      climb -= 1;
      climbed.add(fiber);
      const parent = read(() => fiber.return);
      if (!isNode(parent)) {
        // The root: its current fiber, not a stale alternate.
        const current = read(() => fiber.stateNode.current);
        reactRoots.add(isNode(current) ? current : fiber);
        break;
      }
      fiber = parent;
    }
  }
  const reactName = (type, hops = 0) => {
    if (!isNode(type) || hops > 5) return "";
    const named = text(read(() => type.displayName));
    if (named) return named;
    if (typeof type === "function") return text(read(() => type.name)) || "Anonymous";
    return reactName(read(() => type.render) || read(() => type.type), hops + 1);
  };
  for (const root of reactRoots) {
    kinds.add("react");
    const stack = [];
    push(stack, [root, -1, []]);
    while (stack.length && going()) {
      const [fiber, depth, path] = stack.pop();
      if (!fresh(fiber)) continue;
      const name = reactName(read(() => fiber.type));
      let next = depth;
      let nextPath = path;
      if (name) {
        next = depth + 1;
        const source = read(() => fiber._debugSource);
        const file = text(read(() => source.fileName));
        const place = file ? `${file}:${number(read(() => source.lineNumber))}` : "";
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
      const kids = [];
      const listed = new Set();
      let child = read(() => fiber.child);
      while (isNode(child) && !seen.has(child) && !listed.has(child) && spend()) {
        listed.add(child);
        kids.push(child);
        child = read(() => child.sibling);
      }
      // Already paid for while listing.
      for (const kid of kids.reverse()) stack.push([kid, next, nextPath]);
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
    if (!going()) break;
    const instance = read(() => el.__vue_app__._instance);
    if (!isNode(instance)) continue;
    kinds.add("vue");
    const stack = [];
    push(stack, [read(() => instance.vnode), -1, []]);
    while (stack.length && going()) {
      const [vnode, depth, path] = stack.pop();
      if (!fresh(vnode)) continue;
      let next = depth;
      let nextPath = path;
      const inner = [];
      const component = read(() => vnode.component);
      if (isNode(component)) {
        const type = read(() => component.type);
        const name = vueName(type);
        next = depth + 1;
        if (next <= maxDepth)
          add(
            next,
            name,
            read(() => component.props),
            text(read(() => type.__file)),
            path,
          );
        nextPath = [...path, name];
        inner.push(read(() => component.subTree));
      } else {
        const kids = read(() => {
          const all = vnode.children;
          return Array.isArray(all) ? all.slice(0, 1000) : [];
        });
        if (kids) inner.push(...kids);
      }
      inner.push(read(() => vnode.suspense.activeBranch));
      if (next < maxDepth) for (const kid of inner.reverse()) push(stack, [kid, next, nextPath]);
    }
  }
  // Vue 2: the root instance on its element.
  for (const el of all) {
    if (!going()) break;
    const vm = read(() => el.__vue__);
    if (!isNode(vm) || read(() => vm.$parent)) continue;
    kinds.add("vue");
    const stack = [];
    push(stack, [vm, 0, []]);
    while (stack.length && going()) {
      const [inst, depth, path] = stack.pop();
      if (!fresh(inst)) continue;
      const options = read(() => inst.$options);
      const name =
        text(read(() => options.name)) ||
        text(read(() => options._componentTag)) ||
        (depth === 0 ? "Root" : "Anonymous");
      add(
        depth,
        name,
        read(() => inst.$props),
        text(read(() => options.__file)),
        path,
      );
      const kids = read(() => [...inst.$children].slice(0, 1000)) || [];
      if (depth < maxDepth) for (const kid of kids.reverse()) push(stack, [kid, depth + 1, [...path, name]]);
    }
  }

  // Svelte (dev builds): each element names the file that made it; a new
  // file under an element of another file is a component.
  const svelteFile = (el) => text(read(() => el.__svelte_meta.loc.file));
  if (all.some(svelteFile)) {
    kinds.add("svelte");
    const stack = [];
    push(stack, [document.documentElement, -1, "", []]);
    while (stack.length && going()) {
      const [el, depth, file, path] = stack.pop();
      if (!fresh(el)) continue;
      const own = svelteFile(el);
      let next = depth;
      let nextPath = path;
      if (own && own !== file) {
        const name = own
          .split("/")
          .pop()
          .replace(/\.svelte$/, "");
        next = depth + 1;
        const line = number(read(() => el.__svelte_meta.loc.line));
        if (next <= maxDepth) add(next, name, null, `${own}:${line}`, path);
        nextPath = [...path, name];
      }
      if (next < maxDepth) for (const kid of children(el).reverse()) push(stack, [kid, next, own || file, nextPath]);
    }
  }

  if (!kinds.size) {
    return "No React, Vue or Svelte components found (Svelte shows them only in dev builds).";
  }
  const found = lines.length ? lines.join("\n") : `No component matches ${JSON.stringify(cut(want, 100))}.`;
  const end = full || budget <= 0 ? "\n(cut: too many components)" : "";
  // A lone half of a pair would make the answer unreadable JSON.
  return `${[...kinds].join(", ")}\n${found}${end}`.toWellFormed();
}
