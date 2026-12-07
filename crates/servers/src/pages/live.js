// Ovra's part of a page shown in Preview (`pages.rs`): reload when the
// page's folder changes, and the element pick the person starts from Preview.
// It only ever posts what was picked to the frame's parent; it reads nothing
// from it but "pick on" and "pick off".
(() => {
  "use strict";
  const me = document.currentScript && document.currentScript.src;
  if (!me) return;
  const tail = ".ovra/live.js";
  const root = new URL(me).pathname.slice(0, -tail.length);
  const dir = location.pathname.startsWith(root) ? location.pathname.slice(root.length).replace(/[^/]*$/, "") : "";
  const version = root + ".ovra/v/" + dir;

  let seen = null;
  async function check() {
    if (document.visibilityState === "visible") {
      try {
        const answer = await fetch(version, { cache: "no-store" });
        if (answer.ok) {
          const now = await answer.text();
          if (seen !== null && now !== seen) {
            location.reload();
            return;
          }
          seen = now;
        }
      } catch {
        // Ovra quit or the copy went: the page stays as it is.
      }
    }
    setTimeout(check, 1000);
  }
  void check();

  let picking = false;
  let box = null;

  function outline(el) {
    if (!box) {
      box = document.createElement("div");
      box.style.cssText =
        "position:fixed;pointer-events:none;z-index:2147483647;border:2px solid #2f6fed;" +
        "background:rgba(47,111,237,.12);border-radius:2px;box-sizing:border-box";
      document.documentElement.appendChild(box);
    }
    const r = el.getBoundingClientRect();
    box.style.display = "block";
    box.style.left = r.left + "px";
    box.style.top = r.top + "px";
    box.style.width = r.width + "px";
    box.style.height = r.height + "px";
  }

  function selector(el) {
    const parts = [];
    for (let node = el; node && node.nodeType === 1 && parts.length < 6; node = node.parentElement) {
      const tag = node.tagName.toLowerCase();
      if (node.id && /^[A-Za-z][\w-]*$/.test(node.id)) {
        parts.unshift(tag + "#" + node.id);
        break;
      }
      const parent = node.parentElement;
      const same = parent ? Array.from(parent.children).filter((c) => c.tagName === node.tagName) : [];
      parts.unshift(same.length > 1 ? `${tag}:nth-of-type(${same.indexOf(node) + 1})` : tag);
      if (tag === "body") break;
    }
    return parts.join(" > ");
  }

  function stop() {
    picking = false;
    if (box) box.style.display = "none";
    document.documentElement.style.cursor = "";
  }

  function block(event) {
    if (!picking) return;
    event.preventDefault();
    event.stopPropagation();
  }

  addEventListener(
    "mousemove",
    (event) => {
      if (picking && event.target instanceof Element) outline(event.target);
    },
    true,
  );
  for (const type of ["pointerdown", "mousedown", "mouseup", "pointerup", "dblclick", "submit"]) {
    addEventListener(type, block, true);
  }
  addEventListener(
    "click",
    (event) => {
      if (!picking || !(event.target instanceof Element)) return;
      block(event);
      const el = event.target;
      const text = (el.innerText || el.textContent || "").replace(/\s+/g, " ").trim().slice(0, 200);
      parent.postMessage(
        {
          ovra: "picked",
          pick: { selector: selector(el), tag: el.tagName.toLowerCase(), id: el.id || null, text },
        },
        "*",
      );
      stop();
    },
    true,
  );
  addEventListener(
    "keydown",
    (event) => {
      if (!picking || event.key !== "Escape") return;
      block(event);
      stop();
      parent.postMessage({ ovra: "pick-off" }, "*");
    },
    true,
  );
  addEventListener("message", (event) => {
    if (event.source !== parent || !event.data || event.data.ovra !== "pick") return;
    if (event.data.on) {
      picking = true;
      document.documentElement.style.cursor = "crosshair";
    } else stop();
  });
})();
