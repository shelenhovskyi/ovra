// Lines of a conversation that lie over each other. The owner's Mac build
// showed an answer's time ("yesterday 21:06") over the line under it, a
// question Ovra decided with its Change (2026-12-11): the time is drawn
// under its message in the room between lines and takes none of its own, and
// that line hung close under the message, into the same room. Any part a line
// draws outside its own box (its time, its toolbar, a Change shown on hover)
// lies in room another line may claim, so the check is about every line kind
// at once, not about the time.
//
// `overlappingRows` runs in the page: for each conversation (the list in a
// [role=log]) it takes each line's box and the boxes of what it draws outside
// it, shown or still hidden until hover or focus, and lists every two lines
// whose boxes cross. Two parts that both wait for hover or focus may share
// room (one line has the pointer at a time: a message's time under it and the
// next one's toolbar over it). Menus, dialogs and tooltips float over the
// page on purpose and are left out, as are parts only read out (clipped to
// nothing). With `pairs`, it also sets one line of each kind the
// conversation holds right under one of each other kind, two by two, so a
// kind that never followed another in the test is measured after it too.
//
// Each pair is measured again with the upper line's parts that wait for hover
// or focus taken out: where the lower line stands must not change, or the
// lines keep empty room for something hidden. The owner's next build
// (2026-12-11) showed the first fix for the above as an empty strip between
// an answer and the task line under it, where its time stood while it hid; a
// part shown on hover lies over the lines (MessageBar), it never holds room.
//
// Things of one kind stacked one under another (the same data-testid, the
// same left edge, less than their own height apart) stand at one even gap,
// whether they are in one line or in lines one under the other: the owner saw
// three task lines hung under an answer with the first gap larger than the
// second (2026-12-11), one in a report's line and two in the line of tasks
// the answer named.

export function overlappingRows(pairs = false): string[] {
  const label = (el: Element): string => {
    const id = el.getAttribute("data-testid");
    const text = (el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 40);
    const cls = [...el.classList].filter((c) => !c.startsWith("svelte-")).join(".");
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}${id ? ` [${id}]` : ""}${text ? ` "${text}"` : ""}`;
  };
  const kind = (el: Element): string =>
    `${[...el.classList].filter((c) => !c.startsWith("svelte-")).join(".")} ${el.getAttribute("data-testid") ?? ""}`;
  const floats = "[role=menu], [role=dialog], [role=listbox], [role=tooltip], [popover]";
  const readOnly = (el: Element, row: Element): boolean => {
    for (let a: Element | null = el; a && a !== row; a = a.parentElement)
      if (getComputedStyle(a).clipPath !== "none") return true;
    return false;
  };
  /** Drawn only on hover or focus: it or a box it is in, up to its line, is transparent now. */
  const waits = (el: Element, row: Element): boolean => {
    for (let a: Element | null = el; a && a !== row; a = a.parentElement)
      if (Number(getComputedStyle(a).opacity) === 0) return true;
    return false;
  };
  const crosses = (a: DOMRect, b: DOMRect): boolean =>
    Math.min(a.right, b.right) - Math.max(a.left, b.left) > 0.5 &&
    Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 0.5;
  type Part = { rect: DOMRect; what: string; waits: boolean };
  const shown = (row: Element): boolean => {
    const r = row.getBoundingClientRect();
    return row.checkVisibility() && r.width > 0 && r.height > 0;
  };
  const partsOf = (row: Element): Part[] => {
    const own = row.getBoundingClientRect();
    const found: Part[] = [{ rect: own, what: label(row), waits: false }];
    const outer: Element[] = [];
    for (const el of row.querySelectorAll("*")) {
      if (outer.some((o) => o.contains(el))) continue;
      if (el.closest(floats) || !el.checkVisibility({ visibilityProperty: true })) continue;
      const r = el.getBoundingClientRect();
      if (r.width < 1 || r.height < 1) continue;
      const out =
        r.top < own.top - 0.5 || r.bottom > own.bottom + 0.5 || r.left < own.left - 0.5 || r.right > own.right + 0.5;
      if (!out || readOnly(el, row)) continue;
      outer.push(el);
      found.push({ rect: r, what: `${label(el)} of ${label(row)}`, waits: waits(el, row) });
    }
    return found;
  };
  const crossing = (rows: Element[]): string[] => {
    const parts = rows.map(partsOf);
    const hits: string[] = [];
    for (let i = 0; i < rows.length; i++)
      for (let j = i + 1; j < rows.length; j++)
        for (const a of parts[i] ?? [])
          for (const b of parts[j] ?? [])
            if (!(a.waits && b.waits) && crosses(a.rect, b.rect)) hits.push(`${a.what} over ${b.what}`);
    return hits;
  };
  /** Stacks of one kind of thing in `rows` whose gaps differ. */
  const uneven = (rows: Element[]): string[] => {
    // A gap as wide as the one between the conversation's lines parts two groups: it is no stack.
    const apart = Number.parseFloat(getComputedStyle(rows[0]?.parentElement ?? document.body).rowGap) || Infinity;
    // Things in different drawn boxes (cards with an edge or a fill) are not one stack.
    const boxes = new Map<Element, number>();
    const boxOf = (el: Element, row: Element): number => {
      for (let a = el.parentElement; a && a !== row.parentElement; a = a.parentElement) {
        const cs = getComputedStyle(a);
        const filled = !/^(transparent|rgba\(.*,\s*0\))$/.test(cs.backgroundColor);
        if (filled || Number.parseFloat(cs.borderTopWidth) > 0) {
          if (!boxes.has(a)) boxes.set(a, boxes.size + 1);
          return boxes.get(a) ?? 0;
        }
      }
      return 0;
    };
    const kinds = new Map<string, DOMRect[]>();
    for (const row of rows)
      for (const el of row.querySelectorAll("[data-testid]")) {
        if (!el.checkVisibility({ opacityProperty: true }) || el.closest(floats)) continue;
        const r = el.getBoundingClientRect();
        if (r.width < 1 || r.height < 1) continue;
        const id = `${el.getAttribute("data-testid") ?? ""}#${boxOf(el, row)}`;
        kinds.set(id, [...(kinds.get(id) ?? []), r]);
      }
    const found: string[] = [];
    for (const [id, rects] of kinds) {
      rects.sort((a, b) => a.top - b.top);
      let gaps: number[] = [];
      const flush = () => {
        if (gaps.length > 1 && Math.max(...gaps) - Math.min(...gaps) > 1)
          found.push(`[${id.replace(/#\d+$/, "")}] stacked at uneven gaps: ${gaps.map(Math.round).join(", ")}px`);
        gaps = [];
      };
      for (let i = 1; i < rects.length; i++) {
        const [a, b] = [rects[i - 1] as DOMRect, rects[i] as DOMRect];
        const gap = b.top - a.bottom;
        if (Math.abs(a.left - b.left) <= 1 && gap >= -0.5 && gap < Math.min(a.height, b.height, apart - 0.5))
          gaps.push(gap);
        else flush();
      }
      flush();
    }
    return found;
  };
  const hits: string[] = [];
  for (const log of document.querySelectorAll("[role=log]")) {
    if (!log.checkVisibility()) continue;
    // The conversation's own list: the first list in the log, not a list inside one of its lines.
    const list = log.querySelector("ol, ul");
    if (!list) continue;
    const rows = [...list.children].filter(shown);
    hits.push(...crossing(rows), ...uneven(rows));
    if (!pairs) continue;
    const samples = new Map<string, Element>();
    for (const row of rows) if (!samples.has(kind(row))) samples.set(kind(row), row);
    const kept = [...list.childNodes];
    try {
      for (const above of samples.values())
        for (const below of samples.values()) {
          const two = [above.cloneNode(true) as Element, below.cloneNode(true) as Element];
          list.replaceChildren(...two);
          // A clone plays its entrance again (fading in from transparent): it is measured as it ends.
          for (const motion of list.getAnimations({ subtree: true }))
            try {
              motion.finish();
            } catch {
              // An endless one (a spinner) has no end to finish at.
            }
          for (const hit of [...crossing(two), ...uneven(two)])
            hits.push(`${hit} (${label(below)} set under ${label(above)})`);
          const [upper, lower] = two as [Element, Element];
          const apart = () => lower.getBoundingClientRect().top - upper.getBoundingClientRect().top;
          const was = apart();
          const hidden = [...upper.querySelectorAll("*")].filter(
            (el) => waits(el, upper) && !(el.parentElement && waits(el.parentElement, upper)),
          );
          for (const el of hidden) el.remove();
          const now = apart();
          if (hidden.length > 0 && Math.abs(now - was) > 0.5)
            hits.push(
              `${label(lower)} stands ${Math.round(was - now)}px lower under ${label(upper)} for what shows there only on hover: ${hidden.map(label).join(", ")}`,
            );
        }
    } finally {
      list.replaceChildren(...kept);
    }
  }
  return [...new Set(hits)];
}

// Something laid over a conversation from outside it: a pill, a badge or a
// button placed over the box that scrolls, with nothing kept free under it.
// The owner's Mac build showed "1 waiting" over the steps the Coordinator
// offered (2026-12-11): it lay over the conversation's end. Whatever is
// placed (absolute, fixed or sticky) around a conversation, in the panel
// that holds it, must not cross the part of a line that shows in the
// conversation's frame. Menus, dialogs and tooltips float on purpose, and
// parts that wait for hover or take no pointer (scroll marks) are left out.

export function coveredRows(): string[] {
  const floats = "[role=menu], [role=dialog], [role=listbox], [role=tooltip], [popover]";
  const label = (el: Element): string => {
    const id = el.getAttribute("data-testid");
    const text = (el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 40);
    const cls = [...el.classList].filter((c) => !c.startsWith("svelte-")).join(".");
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}${id ? ` [${id}]` : ""}${text ? ` "${text}"` : ""}`;
  };
  const placed = (el: Element): boolean => ["absolute", "fixed", "sticky"].includes(getComputedStyle(el).position);
  const quiet = (el: Element): boolean => {
    for (let a: Element | null = el; a; a = a.parentElement) {
      const style = getComputedStyle(a);
      if (Number(style.opacity) === 0) return true;
    }
    return getComputedStyle(el).pointerEvents === "none";
  };
  const frameOf = (el: Element): Element => {
    for (let a = el.parentElement; a; a = a.parentElement)
      if (["auto", "scroll"].includes(getComputedStyle(a).overflowY)) return a;
    return el;
  };
  const cut = (a: DOMRect, b: DOMRect): DOMRect | null => {
    const left = Math.max(a.left, b.left);
    const top = Math.max(a.top, b.top);
    const right = Math.min(a.right, b.right);
    const bottom = Math.min(a.bottom, b.bottom);
    return right - left > 0.5 && bottom - top > 0.5 ? new DOMRect(left, top, right - left, bottom - top) : null;
  };
  const hits: string[] = [];
  for (const log of document.querySelectorAll("[role=log]")) {
    if (!log.checkVisibility()) continue;
    const list = log.querySelector("ol, ul");
    if (!list) continue;
    const frame = frameOf(log);
    const panel = frame.parentElement ?? frame;
    const seen = frame.getBoundingClientRect();
    const rows = [...list.children]
      .filter((row) => row.checkVisibility())
      .flatMap((row) => {
        const part = cut(row.getBoundingClientRect(), seen);
        return part ? [{ row, part }] : [];
      });
    const over: Element[] = [];
    for (const el of panel.querySelectorAll("*")) {
      if (log.contains(el) || el.contains(log) || over.some((o) => o.contains(el))) continue;
      if (!placed(el) || el.closest(floats) || !el.checkVisibility({ visibilityProperty: true }) || quiet(el)) continue;
      over.push(el);
    }
    for (const el of over) {
      const box = el.getBoundingClientRect();
      for (const { row, part } of rows) if (cut(box, part)) hits.push(`${label(el)} over ${label(row)}`);
    }
  }
  return [...new Set(hits)];
}
