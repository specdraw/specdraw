// Node.js behavioral & zero-per-frame-IPC verification test for `assets/viewport.js`.
// Run with: `node crates/diagram-desktop/tests/viewport_js_test.mjs`

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const viewportPath = join(here, "../assets/viewport.js");
const source = readFileSync(viewportPath, "utf8");

// Static safety checks: zero eval/new Function; no dioxus.send inside pointermove/wheel body.
assert.ok(source.includes("setPointerCapture"), "must use setPointerCapture");
assert.ok(source.includes("requestAnimationFrame"), "must use requestAnimationFrame");
assert.ok(!source.includes("eval("), "must never call eval()");
assert.ok(!source.includes("new Function"), "must never use new Function");

const { run } = await import(viewportPath);

// Lightweight DOM & window mock implementing Pointer Capture, rAF, SVG guides, and MutationObserver.
class MockElement {
  constructor(tag, attrs = {}) {
    this.tag = tag;
    this.attrs = new Map(Object.entries(attrs));
    this.style = {};
    this.children = [];
    this.parent = null;
    this.listeners = new Map();
    this.capturedPointers = new Set();
    this.isConnected = true;
  }
  get firstChild() {
    return this.children[0] || null;
  }
  appendChild(child) {
    child.parent = this;
    this.children.push(child);
    return child;
  }
  removeChild(child) {
    const idx = this.children.indexOf(child);
    if (idx >= 0) {
      this.children.splice(idx, 1);
      child.parent = null;
    }
    return child;
  }
  setAttribute(k, v) {
    this.attrs.set(k, String(v));
  }
  getAttribute(k) {
    return this.attrs.has(k) ? this.attrs.get(k) : null;
  }
  removeAttribute(k) {
    this.attrs.delete(k);
  }
  hasAttribute(k) {
    return this.attrs.has(k);
  }
  contains(other) {
    let cur = other;
    while (cur) {
      if (cur === this) return true;
      cur = cur.parent;
    }
    return false;
  }
  closest(selector) {
    let cur = this;
    while (cur) {
      if (matchesSelector(cur, selector)) return cur;
      cur = cur.parent;
    }
    return null;
  }
  querySelector(selector) {
    for (const child of this.children) {
      if (matchesSelector(child, selector)) return child;
      const deep = child.querySelector(selector);
      if (deep) return deep;
    }
    return null;
  }
  getBoundingClientRect() {
    return { left: 100, top: 50, width: 1000, height: 700, right: 1100, bottom: 750 };
  }
  setPointerCapture(id) {
    this.capturedPointers.add(id);
  }
  hasPointerCapture(id) {
    return this.capturedPointers.has(id);
  }
  releasePointerCapture(id) {
    this.capturedPointers.delete(id);
  }
  addEventListener(type, fn) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type).add(fn);
  }
  removeEventListener(type, fn) {
    this.listeners.get(type)?.delete(fn);
  }
  dispatch(type, event) {
    for (const fn of this.listeners.get(type) || []) {
      fn(event);
    }
  }
}

function matchesSelector(el, selector) {
  if (selector === "svg") return el.tag === "svg";
  const eq = selector.match(/^\[([a-z0-9-]+)="([^"]+)"\]$/i);
  if (eq) return el.getAttribute(eq[1]) === eq[2];
  const bare = selector.match(/^\[([a-z0-9-]+)\]$/i);
  if (bare) return el.hasAttribute(bare[1]);
  return false;
}

const stage = new MockElement("div", { "data-studio-stage": "stage-test" });
const transformEl = new MockElement("div", { "data-studio-transform": "true" });
const svg = new MockElement("svg");
const nodeA = new MockElement("g", { "data-node": "ir_codec" });
const nodeB = new MockElement("g", { "data-node": "desktop" });
const edgeE1 = new MockElement("path", { "data-edge": "e1" });
const highlightRing = new MockElement("div", {
  "data-studio-highlight": "true",
  "data-studio-highlight-id": "ir_codec",
});
svg.appendChild(nodeA);
svg.appendChild(nodeB);
svg.appendChild(edgeE1);
transformEl.appendChild(svg);
transformEl.appendChild(highlightRing);
stage.appendChild(transformEl);

const rafQueue = new Map();
let nextRafId = 1;
function flushRaf() {
  const callbacks = [...rafQueue.values()];
  rafQueue.clear();
  for (const cb of callbacks) cb();
}

let observerCb = null;
globalThis.MutationObserver = class {
  constructor(cb) {
    observerCb = cb;
  }
  observe() {}
  disconnect() {}
};
globalThis.requestAnimationFrame = (cb) => {
  const id = nextRafId++;
  rafQueue.set(id, cb);
  return id;
};
globalThis.cancelAnimationFrame = (id) => {
  rafQueue.delete(id);
};
globalThis.document = {
  documentElement: new MockElement("html"),
  querySelector: (sel) => (matchesSelector(stage, sel) ? stage : stage.querySelector(sel)),
  createElementNS: (_ns, tag) => new MockElement(tag),
};
globalThis.window = new MockElement("window");

// Channel bridge mimicking Dioxus eval `dioxus.send` / `dioxus.recv`.
const sent = [];
const recvQueue = [];
let recvWaiter = null;
function pushCommand(cmd) {
  if (recvWaiter) {
    const r = recvWaiter;
    recvWaiter = null;
    r(cmd);
  } else {
    recvQueue.push(cmd);
  }
}
const dioxus = {
  send(msg) {
    sent.push(msg);
  },
  recv() {
    if (recvQueue.length > 0) return Promise.resolve(recvQueue.shift());
    return new Promise((resolve) => {
      recvWaiter = resolve;
    });
  },
};

const runPromise = run(dioxus);

// 1. Send Init command with 2 peer boxes.
pushCommand({
  type: "init",
  stage_id: "stage-test",
  camera: { zoom: 1.0, pan_x: 20.0, pan_y: 30.0 },
  grid_step: 8.0,
  snap_tol: 6.0,
  peers: [
    { id: "ir_codec", x: 100, y: 100, w: 120, h: 60 },
    { id: "desktop", x: 300, y: 150, w: 120, h: 60 },
  ],
});
await new Promise((r) => setTimeout(r, 10));
assert.equal(transformEl.style.transform, "matrix(1.0000, 0, 0, 1.0000, 20.00, 30.00)");
assert.deepEqual(sent, [{ type: "stage_resized", width: 1000, height: 700 }]);
sent.length = 0;

// 2. Pan test: 100 pointermove frames -> ZERO IPC during move, 1 viewport_commit on pointerup.
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 1,
  clientX: 400,
  clientY: 300,
  target: stage,
  preventDefault() {},
});
assert.equal(stage.hasPointerCapture(1), true, "pointer must be captured during pan");
for (let i = 1; i <= 100; i++) {
  stage.dispatch("pointermove", { pointerId: 1, clientX: 400 + i, clientY: 300 + i * 0.5 });
}
assert.equal(sent.length, 0, "MUST emit zero IPC messages during 100 pan pointermove frames");
flushRaf();
assert.equal(transformEl.style.transform, "matrix(1.0000, 0, 0, 1.0000, 120.00, 80.00)");

stage.dispatch("pointerup", { pointerId: 1, clientX: 500, clientY: 350 });
assert.equal(stage.hasPointerCapture(1), false, "pointer capture must be released on pointerup");
assert.equal(sent.length, 1, "MUST emit exactly 1 commit on pan pointerup");
assert.deepEqual(sent[0], { type: "viewport_commit", zoom: 1.0, pan_x: 120, pan_y: 80 });
sent.length = 0;

// 3. Wheel zoom test: 25 rapid wheel events -> ZERO sync IPC, 1 debounced commit.
for (let i = 0; i < 25; i++) {
  stage.dispatch("wheel", {
    clientX: 600,
    clientY: 400,
    deltaY: -12,
    preventDefault() {},
  });
}
assert.equal(sent.length, 0, "MUST emit zero synchronous IPC messages during rapid wheel ticks");
flushRaf();
assert.ok(transformEl.style.transform.startsWith("matrix("));
await new Promise((r) => setTimeout(r, 240));
assert.equal(sent.length, 1, "MUST emit exactly 1 debounced commit after wheel settles");
assert.equal(sent[0].type, "viewport_commit");
assert.ok(sent[0].zoom > 1.0, "negative deltaY must zoom in");
sent.length = 0;

// Reset camera back to 1.0 via Rust SetCamera command.
pushCommand({ type: "set_camera", camera: { zoom: 1.0, pan_x: 0, pan_y: 0 } });
await new Promise((r) => setTimeout(r, 10));
assert.equal(transformEl.style.transform, "matrix(1.0000, 0, 0, 1.0000, 0.00, 0.00)");

// 4. Node drag test: 50 pointermove frames -> ZERO IPC during drag, peer magnetic align + guide line, 1 commit on pointerup.
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 2,
  clientX: 150,
  clientY: 130,
  target: nodeA,
  preventDefault() {},
});
for (let i = 1; i <= 50; i++) {
  // Final raw delta: (+21, +47) -> x snaps to 8px grid (+24), y magnetically snaps to peer desktop.y=150 (+50).
  const frac = i / 50;
  stage.dispatch("pointermove", {
    pointerId: 2,
    clientX: 150 + 21 * frac,
    clientY: 130 + 47 * frac,
  });
}
assert.equal(sent.length, 0, "MUST emit zero IPC messages during 50 node drag frames");
flushRaf();
assert.equal(nodeA.getAttribute("transform"), "translate(24, 50)");
assert.equal(highlightRing.style.transform, "translate(24px, 50px)", "highlight ring must follow dragged node at 60fps");
const guidesLayer = svg.querySelector("[data-studio-guides]");
assert.ok(guidesLayer && guidesLayer.children.length === 1, "must render 1 horizontal alignment guide line");
assert.equal(guidesLayer.children[0].getAttribute("y1"), "150.0");

stage.dispatch("pointerup", { pointerId: 2, clientX: 171, clientY: 177 });
assert.equal(highlightRing.style.transform, "", "highlight ring transform must reset on pointerup");
assert.equal(guidesLayer.children.length, 0, "guides must clear on pointerup");
assert.equal(sent.length, 1, "MUST emit exactly 1 node_drag_commit on pointerup");
assert.deepEqual(sent[0], { type: "node_drag_commit", node_id: "ir_codec", dx: 24, dy: 50 });
sent.length = 0;

// 5. Click without drag selects node/edge without emitting drag commit.
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 3,
  clientX: 200,
  clientY: 200,
  target: edgeE1,
  preventDefault() {},
});
stage.dispatch("pointerup", { pointerId: 3, clientX: 201, clientY: 200 });
assert.deepEqual(sent, [{ type: "select_entity", entity_id: "e1", entity_kind: "edge" }]);
sent.length = 0;

// 6. Right-click contextmenu forwards exact viewport coordinates and hit target.
let prevented = false;
stage.dispatch("contextmenu", {
  clientX: 432,
  clientY: 278,
  target: nodeB,
  preventDefault() {
    prevented = true;
  },
});
assert.equal(prevented, true);
assert.deepEqual(sent, [
  {
    type: "context_menu_request",
    client_x: 432,
    client_y: 278,
    entity_id: "desktop",
    entity_kind: "node",
  },
]);

// 6b. Space inside an input must NOT activate pan-mode, and double-click on empty background emits fit_request.
const fakeInput = new MockElement("input");
window.dispatch("keydown", { code: "Space", target: fakeInput });
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 4,
  clientX: 150,
  clientY: 130,
  target: nodeA,
  preventDefault() {},
});
stage.dispatch("pointerup", { pointerId: 4, clientX: 150, clientY: 130 });
assert.deepEqual(sent.at(-1), { type: "select_entity", entity_id: "ir_codec", entity_kind: "node" });
sent.length = 0;

stage.dispatch("dblclick", { target: stage });
assert.deepEqual(sent, [{ type: "fit_request" }]);
sent.length = 0;

// 7. Unmount cleanup via guarded MutationObserver.
stage.isConnected = false;
observerCb([{ removedNodes: [stage] }]);
await runPromise;
assert.equal(stage.listeners.get("pointermove")?.size || 0, 0, "must remove pointermove listener on unmount");

console.log("PASS: viewport.js zero-IPC pan/zoom/drag/guides/contextmenu/cleanup verified.");
