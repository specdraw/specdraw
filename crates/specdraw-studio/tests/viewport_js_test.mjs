// Node.js behavioral & zero-per-frame-IPC verification test for `assets/viewport.js`.
// Run with: `node crates/specdraw-studio/tests/viewport_js_test.mjs`

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const viewportPath = join(here, "../assets/viewport.js");
const source = readFileSync(viewportPath, "utf8");

// Static safety checks: zero eval/new Function; uses Pointer Capture + rAF + matrix transform.
assert.ok(source.includes("setPointerCapture"), "must use setPointerCapture");
assert.ok(source.includes("lostpointercapture"), "must handle lostpointercapture");
assert.ok(source.includes("requestAnimationFrame"), "must use requestAnimationFrame");
assert.ok(!source.includes("eval("), "must never call eval()");
assert.ok(!source.includes("new Function"), "must never use new Function");

const { run } = await import(viewportPath);

// Lightweight DOM & window mock implementing Pointer Capture, rAF, classList, querySelectorAll, and MutationObserver.
class MockElement {
  constructor(tag, attrs = {}) {
    this.tag = tag;
    this.tagName = tag.toUpperCase();
    this.attrs = new Map(Object.entries(attrs));
    this.style = {};
    this.children = [];
    this.parent = null;
    this.listeners = new Map();
    this.capturedPointers = new Set();
    this.isConnected = true;
    const self = this;
    this.classList = {
      add(cls) {
        const set = new Set((self.attrs.get("class") || "").split(/\s+/).filter(Boolean));
        set.add(cls);
        self.attrs.set("class", [...set].join(" "));
      },
      remove(cls) {
        const set = new Set((self.attrs.get("class") || "").split(/\s+/).filter(Boolean));
        set.delete(cls);
        if (set.size === 0) self.attrs.delete("class");
        else self.attrs.set("class", [...set].join(" "));
      },
      contains(cls) {
        return (self.attrs.get("class") || "").split(/\s+/).includes(cls);
      },
    };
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
    return this.querySelectorAll(selector)[0] || null;
  }
  querySelectorAll(selector) {
    const results = [];
    const walk = (node) => {
      for (const child of node.children) {
        if (matchesSelector(child, selector)) results.push(child);
        walk(child);
      }
    };
    walk(this);
    return results;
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

function matchesSingle(el, sel) {
  const s = sel.trim();
  if (!s) return false;
  if (s.startsWith(".")) return el.classList.contains(s.slice(1));
  if (/^[a-z]+$/i.test(s)) return el.tag.toLowerCase() === s.toLowerCase();
  const eq = s.match(/^\[([a-z0-9-]+)="([^"]+)"\]$/i);
  if (eq) return el.getAttribute(eq[1]) === eq[2];
  const bare = s.match(/^\[([a-z0-9-]+)\]$/i);
  if (bare) return el.hasAttribute(bare[1]);
  return false;
}

function matchesSelector(el, selector) {
  return selector.split(",").some((part) => matchesSingle(el, part));
}

const stage = new MockElement("div", { "data-studio-stage": "stage-test" });
const transformEl = new MockElement("div", { "data-studio-transform": "true" });
const svg = new MockElement("svg", { "data-diagram-kind": "flowchart" });
const nodeA = new MockElement("g", { "data-node": "ir_codec" });
const nodeB = new MockElement("g", { "data-node": "desktop" });
const nodeC = new MockElement("g", { "data-node": "isolated" });
const edgeE1 = new MockElement("path", {
  class: "specdraw-edge",
  "data-edge": "e1",
  "data-from": "ir_codec",
  "data-to": "desktop",
  "data-from-side": "right",
  "data-to-side": "left",
  "data-edge-points": "220.0,130.0;260.0,130.0;260.0,180.0;300.0,180.0",
  d: "M 220.0 130.0 L 300.0 180.0",
});
const edgeE1Pulse = new MockElement("path", {
  class: "specdraw-pulse",
  "data-edge-pulse": "e1",
  "data-from": "ir_codec",
  "data-to": "desktop",
  d: "M 220.0 130.0 L 300.0 180.0",
});
const edgeE1Label = new MockElement("g", {
  "data-edge-label": "e1",
  "data-edge": "e1",
  "data-from": "ir_codec",
  "data-to": "desktop",
  "data-label-cx": "260.0",
  "data-label-cy": "155.0",
});
const edgeSelf = new MockElement("path", {
  class: "specdraw-edge",
  "data-edge": "e_self",
  "data-from": "ir_codec",
  "data-to": "ir_codec",
  d: "M 220.0 115.0 L 248.0 115.0 L 248.0 145.0 L 220.0 145.0",
});
const highlightRing = new MockElement("div", {
  "data-studio-highlight": "true",
  "data-studio-highlight-id": "ir_codec",
});
svg.appendChild(nodeA);
svg.appendChild(nodeB);
svg.appendChild(nodeC);
svg.appendChild(edgeE1);
svg.appendChild(edgeE1Pulse);
svg.appendChild(edgeE1Label);
svg.appendChild(edgeSelf);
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
const docListeners = new Map();
let docHidden = false;
let docFocused = true;
globalThis.document = {
  documentElement: new MockElement("html"),
  get hidden() {
    return docHidden;
  },
  hasFocus() {
    return docFocused;
  },
  addEventListener(type, fn) {
    if (!docListeners.has(type)) docListeners.set(type, new Set());
    docListeners.get(type).add(fn);
  },
  removeEventListener(type, fn) {
    docListeners.get(type)?.delete(fn);
  },
  dispatch(type, event) {
    for (const fn of docListeners.get(type) || []) fn(event);
  },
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

// 1. Send Init command with 3 peer boxes.
pushCommand({
  type: "init",
  stage_id: "stage-test",
  camera: { zoom: 1.0, pan_x: 20.0, pan_y: 30.0 },
  grid_step: 8.0,
  snap_tol: 6.0,
  peers: [
    { id: "ir_codec", x: 100, y: 100, w: 120, h: 60 },
    { id: "desktop", x: 300, y: 150, w: 120, h: 60 },
    { id: "isolated", x: 600, y: 100, w: 100, h: 60 },
  ],
});
await new Promise((r) => setTimeout(r, 10));
assert.equal(transformEl.style.transform, "matrix(1.0000, 0, 0, 1.0000, 20.00, 30.00)");
assert.deepEqual(sent, [{ type: "stage_resized", width: 1000, height: 700 }]);
sent.length = 0;

// 2. Hover dependency highlighting: hovering ir_codec dims isolated node while keeping desktop + e1 bright.
stage.dispatch("pointermove", { pointerId: 9, target: nodeA });
assert.equal(nodeC.classList.contains("specdraw-dimmed"), true, "unrelated node must dim on hover");
assert.equal(nodeB.classList.contains("specdraw-dimmed"), false, "connected neighbor must remain bright");
assert.equal(edgeE1.classList.contains("specdraw-edge-related"), true, "incident edge must highlight");
stage.dispatch("pointerleave", {});
assert.equal(nodeC.classList.contains("specdraw-dimmed"), false, "hover dimming must clear on pointerleave");

// 3. Pan test: 100 pointermove frames -> ZERO IPC during move, 1 viewport_commit on pointerup.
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

// 4a. macOS trackpad 2-finger smooth pan: 20 2D pixel ticks + mid-swipe velocity spike -> pan only (zoom unchanged), ZERO sync IPC, 1 debounced commit.
for (let i = 0; i < 20; i++) {
  stage.dispatch("wheel", {
    clientX: 600,
    clientY: 400,
    deltaX: 6,
    deltaY: 4,
    deltaMode: 0,
    ctrlKey: false,
    metaKey: false,
    preventDefault() {},
  });
}
// Fast momentum spike mid-swipe (deltaX=0, |deltaY|>=100) must stay sticky in pan mode!
stage.dispatch("wheel", {
  clientX: 600,
  clientY: 400,
  deltaX: 0,
  deltaY: -120,
  deltaMode: 0,
  ctrlKey: false,
  metaKey: false,
  preventDefault() {},
});
assert.equal(sent.length, 0, "MUST emit zero synchronous IPC messages during trackpad pan");
flushRaf();
await new Promise((r) => setTimeout(r, 240));
assert.equal(sent.length, 1, "MUST emit exactly 1 debounced commit after trackpad pan settles");
assert.equal(sent[0].type, "viewport_commit");
assert.equal(sent[0].zoom, 1.0, "trackpad 2-finger pan must NOT change zoom");
assert.equal(sent[0].pan_x, 0, "20 * deltaX=6 must pan pan_x from 120 to 0");
assert.equal(sent[0].pan_y, 120, "20 * deltaY=4 then -120 must pan pan_y from 80 to 120");
sent.length = 0;

// 4b. Trackpad pinch-to-zoom (ctrlKey=true): 15 rapid ticks -> ZERO sync IPC, zooms in smoothly.
for (let i = 0; i < 15; i++) {
  stage.dispatch("wheel", {
    clientX: 600,
    clientY: 400,
    deltaX: 0,
    deltaY: -6,
    deltaMode: 0,
    ctrlKey: true,
    metaKey: false,
    preventDefault() {},
  });
}
assert.equal(sent.length, 0, "MUST emit zero synchronous IPC messages during pinch-to-zoom");
flushRaf();
assert.ok(transformEl.style.transform.startsWith("matrix("));
await new Promise((r) => setTimeout(r, 240));
assert.equal(sent.length, 1, "MUST emit exactly 1 debounced commit after pinch settles");
assert.equal(sent[0].type, "viewport_commit");
assert.ok(sent[0].zoom > 1.5, "pinch-out (ctrlKey + negative deltaY) must zoom in decisively");
sent.length = 0;

// 4c. Cmd+wheel (metaKey=true) zoom test -> ZERO sync IPC, zooms out on positive deltaY.
const zoomBeforeCmdWheel = Number(transformEl.style.transform.match(/matrix\(([0-9.]+)/)[1]);
for (let i = 0; i < 10; i++) {
  stage.dispatch("wheel", {
    clientX: 600,
    clientY: 400,
    deltaX: 0,
    deltaY: 12,
    deltaMode: 0,
    ctrlKey: false,
    metaKey: true,
    preventDefault() {},
  });
}
assert.equal(sent.length, 0, "MUST emit zero synchronous IPC messages during Cmd+wheel");
flushRaf();
await new Promise((r) => setTimeout(r, 240));
assert.equal(sent.length, 1);
assert.ok(sent[0].zoom < zoomBeforeCmdWheel, "Cmd+wheel positive deltaY must zoom out");
sent.length = 0;

// 4d. External discrete mouse wheel (deltaMode=1 line mode & deltaMode=0 notched 120px) -> zooms in!
pushCommand({ type: "set_camera", camera: { zoom: 1.0, pan_x: 0, pan_y: 0 } });
await new Promise((r) => setTimeout(r, 10));
stage.dispatch("wheel", {
  clientX: 600,
  clientY: 400,
  deltaX: 0,
  deltaY: -3,
  deltaMode: 1,
  ctrlKey: false,
  metaKey: false,
  preventDefault() {},
});
assert.equal(sent.length, 0);
flushRaf();
await new Promise((r) => setTimeout(r, 240));
assert.equal(sent.length, 1);
assert.ok(sent[0].zoom > 1.05, "line-mode mouse wheel must zoom in");
sent.length = 0;

pushCommand({ type: "set_camera", camera: { zoom: 1.0, pan_x: 0, pan_y: 0 } });
await new Promise((r) => setTimeout(r, 10));
stage.dispatch("wheel", {
  clientX: 600,
  clientY: 400,
  deltaX: 0,
  deltaY: -120,
  deltaMode: 0,
  ctrlKey: false,
  metaKey: false,
  preventDefault() {},
});
assert.equal(sent.length, 0);
flushRaf();
await new Promise((r) => setTimeout(r, 240));
assert.equal(sent.length, 1);
assert.ok(sent[0].zoom > 1.1, "notched 120px pixel-mode mouse wheel must zoom in");
sent.length = 0;

// Reset camera back to 1.0 via Rust SetCamera command.
pushCommand({ type: "set_camera", camera: { zoom: 1.0, pan_x: 0, pan_y: 0 } });
await new Promise((r) => setTimeout(r, 10));
assert.equal(transformEl.style.transform, "matrix(1.0000, 0, 0, 1.0000, 0.00, 0.00)");

// 5. Node drag with LIVE edge rubber-banding: 50 frames -> ZERO IPC, edges & pulse & label follow live!
const origEdgeD = edgeE1.getAttribute("d");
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
assert.notEqual(edgeE1.getAttribute("d"), origEdgeD, "connected orthogonal edge path MUST rubber-band live during drag");
assert.equal(edgeE1Pulse.getAttribute("d"), edgeE1.getAttribute("d"), "flow pulse overlay MUST stay synchronized with live edge");
assert.ok(edgeE1Label.getAttribute("transform")?.startsWith("translate("), "edge label pill MUST move with live edge");
assert.equal(edgeSelf.getAttribute("transform"), "translate(24, 50)", "self-loop MUST translate cleanly with node");

const guidesLayer = svg.querySelector("[data-studio-guides]");
assert.ok(guidesLayer && guidesLayer.children.length === 1, "must render 1 horizontal alignment guide line");
assert.equal(guidesLayer.children[0].getAttribute("y1"), "150.0");

stage.dispatch("pointerup", { pointerId: 2, clientX: 171, clientY: 177 });
assert.equal(highlightRing.style.transform, "", "highlight ring transform must reset on pointerup");
assert.equal(guidesLayer.children.length, 0, "guides must clear on pointerup");
assert.equal(sent.length, 1, "MUST emit exactly 1 node_drag_commit on pointerup");
assert.deepEqual(sent[0], { type: "node_drag_commit", node_id: "ir_codec", dx: 24, dy: 50 });
sent.length = 0;

// 5b. Escape mid-drag cancels cleanly, restores original edge path & node transform, and emits ZERO IPC!
edgeE1.setAttribute("d", origEdgeD);
edgeE1Pulse.setAttribute("d", origEdgeD);
edgeE1Label.removeAttribute("transform");
nodeA.removeAttribute("transform");
edgeSelf.removeAttribute("transform");

stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 10,
  clientX: 150,
  clientY: 130,
  target: nodeA,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 10, clientX: 190, clientY: 170 });
flushRaf();
assert.notEqual(edgeE1.getAttribute("d"), origEdgeD);
window.dispatch("keydown", { code: "Escape", preventDefault() {} });
assert.equal(nodeA.getAttribute("transform"), null, "Escape must restore node transform");
assert.equal(edgeE1.getAttribute("d"), origEdgeD, "Escape must restore original edge path");
assert.equal(edgeE1Label.getAttribute("transform"), null, "Escape must restore edge label transform");
assert.equal(sent.length, 0, "Escape cancel must emit ZERO IPC");

// 6. SetSelection on edge applies .specdraw-edge-selected & .specdraw-label-selected.
pushCommand({ type: "set_selection", entity_id: "e1", entity_kind: "edge" });
await new Promise((r) => setTimeout(r, 10));
assert.equal(edgeE1.classList.contains("specdraw-edge-selected"), true);
assert.equal(edgeE1Label.classList.contains("specdraw-label-selected"), true);
pushCommand({ type: "set_selection", entity_id: null, entity_kind: null });
await new Promise((r) => setTimeout(r, 10));
assert.equal(edgeE1.classList.contains("specdraw-edge-selected"), false);

// 7. Sequence diagram participant drag locks Y axis (dy=0) and stretches horizontal message arrow live.
svg.setAttribute("data-diagram-kind", "sequence");
const p1Head = new MockElement("g", { "data-node": "p1" });
const p1Foot = new MockElement("g", { "data-node": "p1_footer" });
const p1Life = new MockElement("line", { "data-seq-lifeline": "p1" });
const seqMsg = new MockElement("path", {
  class: "specdraw-edge",
  "data-edge": "p1->p2",
  "data-seq-msg": "true",
  "data-from": "p1",
  "data-to": "p2",
  d: "M 160.0 200.0 L 357.0 200.0",
});
const seqArrow = new MockElement("polygon", {
  "data-seq-arrow": "p1->p2",
  "data-from": "p1",
  "data-to": "p2",
  points: "360.0,200.0 351.0,195.5 351.0,204.5",
});
svg.appendChild(p1Head);
svg.appendChild(p1Foot);
svg.appendChild(p1Life);
svg.appendChild(seqMsg);
svg.appendChild(seqArrow);
pushCommand({
  type: "update_peers",
  peers: [
    { id: "p1", x: 100, y: 80, w: 120, h: 48 },
    { id: "p2", x: 300, y: 80, w: 120, h: 48 },
  ],
});
await new Promise((r) => setTimeout(r, 10));
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 11,
  clientX: 160,
  clientY: 100,
  target: p1Head,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 11, clientX: 200, clientY: 180 });
flushRaf();
assert.equal(p1Head.getAttribute("transform"), "translate(40, 0)", "sequence participant must lock dy=0");
assert.equal(p1Foot.getAttribute("transform"), "translate(40, 0)", "sequence footer must follow header");
assert.equal(p1Life.getAttribute("transform"), "translate(40, 0)", "sequence lifeline must follow header");
assert.equal(seqMsg.getAttribute("d"), "M 200.0 200.0 L 357.0 200.0", "sequence message start must stretch live");
stage.dispatch("pointerup", { pointerId: 11, clientX: 200, clientY: 180 });
assert.deepEqual(sent, [{ type: "node_drag_commit", node_id: "p1", dx: 40, dy: 0 }]);
sent.length = 0;

// 7b. Mindmap drag redraws depth-1 tapered Bezier ribbon and depth-2 curve live at 60fps.
svg.setAttribute("data-diagram-kind", "mindmap");
const mmRoot = new MockElement("g", { "data-node": "root" });
const mmChild = new MockElement("g", { "data-node": "b_ir" });
const mmLeaf = new MockElement("g", { "data-node": "k_arch" });
const mmRibbon = new MockElement("path", {
  "data-branch-from": "root",
  "data-branch-to": "b_ir",
  "data-branch-depth": "1",
  "data-branch-dir": "right",
  d: "M 200.0 196.8 C 248.0 196.8, 256.0 198.8, 300.0 198.8 L 300.0 201.2 C 256.0 201.2, 248.0 203.2, 200.0 203.2 Z",
});
const mmCurve = new MockElement("path", {
  "data-branch-from": "b_ir",
  "data-branch-to": "k_arch",
  "data-branch-depth": "2",
  "data-branch-dir": "right",
  d: "M 420.0 200.0 C 468.0 200.0, 476.0 200.0, 520.0 200.0",
});
svg.appendChild(mmRoot);
svg.appendChild(mmChild);
svg.appendChild(mmLeaf);
svg.appendChild(mmRibbon);
svg.appendChild(mmCurve);
pushCommand({
  type: "update_peers",
  peers: [
    { id: "root", x: 60, y: 170, w: 140, h: 60 },
    { id: "b_ir", x: 300, y: 175, w: 120, h: 50 },
    { id: "k_arch", x: 520, y: 180, w: 110, h: 40 },
  ],
});
await new Promise((r) => setTimeout(r, 10));
const origRibbonD = mmRibbon.getAttribute("d");
const origCurveD = mmCurve.getAttribute("d");
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 12,
  clientX: 350,
  clientY: 200,
  target: mmChild,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 12, clientX: 374, clientY: 232 });
flushRaf();
assert.notEqual(mmRibbon.getAttribute("d"), origRibbonD, "depth-1 mindmap ribbon must follow dragged child live");
assert.ok(mmRibbon.getAttribute("d").endsWith(" Z"), "depth-1 ribbon must preserve closed tapered path");
assert.notEqual(mmCurve.getAttribute("d"), origCurveD, "depth-2 mindmap curve must follow dragged parent live");
window.dispatch("keydown", { code: "Escape", preventDefault() {} });
assert.equal(mmRibbon.getAttribute("d"), origRibbonD, "Escape must restore mindmap ribbon");
assert.equal(mmCurve.getAttribute("d"), origCurveD, "Escape must restore mindmap curve");
assert.equal(sent.length, 0);

// 8. Click without drag selects edge without emitting drag commit.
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

// 9. Right-click contextmenu forwards exact viewport coordinates and hit target,
//    and never enters waypoint drag mode even when triggered on a waypoint handle.
let prevented = false;
stage.dispatch("contextmenu", {
  button: 2,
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
    svg_x: 332,
    svg_y: 228,
    entity_id: "desktop",
    entity_kind: "node",
  },
]);
sent.length = 0;

const fakeWpHandle = new MockElement("circle", {
  "data-edge-handle": "waypoint",
  "data-edge-key": "e1",
  "data-wp-idx": "0",
  cx: "260",
  cy: "180",
});
edgeE1.appendChild(fakeWpHandle);
let wpCtxPrevented = false;
stage.dispatch("contextmenu", {
  button: 0,
  pointerId: 99,
  clientX: 260,
  clientY: 180,
  target: fakeWpHandle,
  preventDefault() {
    wpCtxPrevented = true;
  },
});
assert.equal(wpCtxPrevented, true);
assert.deepEqual(sent, [
  {
    type: "context_menu_request",
    client_x: 260,
    client_y: 180,
    svg_x: 160,
    svg_y: 130,
    entity_id: "e1",
    entity_kind: "edge",
  },
]);
sent.length = 0;
stage.dispatch("pointermove", { pointerId: 99, clientX: 300, clientY: 210 });
stage.dispatch("pointerup", { pointerId: 99, clientX: 300, clientY: 210 });
assert.equal(sent.length, 0, "contextmenu on waypoint handle must never start a waypoint drag");
edgeE1.children.pop();

// 10. Space inside an input must NOT activate pan-mode, and double-click on empty background emits fit_request.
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

// 10b. Double-clicking a node or edge emits `edit_entity_label` for direct Inspector rename.
stage.dispatch("dblclick", { target: nodeA });
assert.deepEqual(sent, [
  { type: "edit_entity_label", entity_id: "ir_codec", entity_kind: "node" },
]);
sent.length = 0;
stage.dispatch("dblclick", { target: edgeE1 });
assert.deepEqual(sent, [
  { type: "edit_entity_label", entity_id: "e1", entity_kind: "edge" },
]);
sent.length = 0;

// 11. Singleton teardown guard + free 1px arbitrary drop + Shift 8px snap + Alt guide bypass + no cross-edge collision snap!
const sent2 = [];
const recvQueue2 = [];
let recvWaiter2 = null;
function pushCommand2(cmd) {
  if (recvWaiter2) {
    const r = recvWaiter2;
    recvWaiter2 = null;
    r(cmd);
  } else {
    recvQueue2.push(cmd);
  }
}
const dioxus2 = {
  send(msg) {
    sent2.push(msg);
  },
  recv() {
    if (recvQueue2.length > 0) return Promise.resolve(recvQueue2.shift());
    return new Promise((resolve) => {
      recvWaiter2 = resolve;
    });
  },
};

// Re-initialize on the SAME live `stage` without unmounting — old instance MUST auto-teardown cleanly!
svg.setAttribute("data-diagram-kind", "flowchart");
const runPromise2 = run(dioxus2);
pushCommand2({
  type: "init",
  stage_id: "stage-test",
  camera: { zoom: 1.0, pan_x: 0.0, pan_y: 0.0 },
  grid_step: 1.0,
  snap_tol: 4.5,
  peers: [
    { id: "ir_codec", x: 100, y: 100, w: 120, h: 60 },
    { id: "desktop", x: 300, y: 150, w: 120, h: 60 },
  ],
});
await new Promise((r) => setTimeout(r, 10));
await runPromise; // Previous instance must have resolved cleanly via singleton guard!
sent.length = 0;
sent2.length = 0;

// 11a. Arbitrary free 1px drop (+23, +31) lands at exact (+23, +31) and emits ONLY 1 commit (no duplicate from old instance!).
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 20,
  clientX: 150,
  clientY: 130,
  target: nodeA,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 20, clientX: 173, clientY: 161 });
flushRaf();
stage.dispatch("pointerup", { pointerId: 20, clientX: 173, clientY: 161 });
assert.equal(sent.length, 0, "torn-down first instance must emit ZERO events");
assert.deepEqual(sent2, [{ type: "node_drag_commit", node_id: "ir_codec", dx: 23, dy: 31 }]);
sent2.length = 0;

// 11b. Cross-edge proximity (ir_codec.right=298 near desktop.left=300) must NOT snap into 0px edge collision!
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 21,
  clientX: 150,
  clientY: 130,
  target: nodeA,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 21, clientX: 228, clientY: 141 });
flushRaf();
assert.equal(guidesLayer.children.length, 0, "cross-edge left↔right proximity must not trigger magnetic snap");
stage.dispatch("pointerup", { pointerId: 21, clientX: 228, clientY: 141 });
assert.deepEqual(sent2, [{ type: "node_drag_commit", node_id: "ir_codec", dx: 78, dy: 11 }]);
sent2.length = 0;

// 11c. Shift snaps to 8px grid; Alt bypasses alignment guide (y+48 would otherwise snap to desktop.y=150 -> +50).
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 22,
  clientX: 150,
  clientY: 130,
  target: nodeA,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 22, clientX: 173, clientY: 161, shiftKey: true });
flushRaf();
stage.dispatch("pointerup", { pointerId: 22, clientX: 173, clientY: 161, shiftKey: true });
assert.deepEqual(sent2, [{ type: "node_drag_commit", node_id: "ir_codec", dx: 24, dy: 32 }]);
sent2.length = 0;

stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 23,
  clientX: 150,
  clientY: 130,
  target: nodeA,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 23, clientX: 173, clientY: 178, altKey: true });
flushRaf();
stage.dispatch("pointerup", { pointerId: 23, clientX: 173, clientY: 178, altKey: true });
assert.deepEqual(sent2, [{ type: "node_drag_commit", node_id: "ir_codec", dx: 23, dy: 48 }]);
sent2.length = 0;

// 11d. Interactive edge waypoint handles: select edge -> insert midpoint drag (zero per-frame IPC) -> Escape cancel -> move & double-click remove.
pushCommand2({ type: "set_selection", entity_id: "e1", entity_kind: "edge" });
await new Promise((r) => setTimeout(r, 10));
const handlesLayer = svg.querySelector("[data-studio-edge-handles]");
assert.ok(handlesLayer, "selecting orthogonal edge must render waypoint handles layer");
const insertHandles = handlesLayer.querySelectorAll('[data-edge-handle="insert"]');
assert.ok(insertHandles.length >= 2, `expected >= 2 midpoint insert handles, got ${insertHandles.length}`);

// Drag first midpoint handle across 30 frames with ZERO per-frame IPC!
const firstMid = insertHandles[0];
const midCx = Number(firstMid.getAttribute("cx"));
const midCy = Number(firstMid.getAttribute("cy"));
const origWpEdgeD = edgeE1.getAttribute("d");
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 30,
  clientX: midCx,
  clientY: midCy,
  target: firstMid,
  preventDefault() {},
});
for (let f = 1; f <= 30; f++) {
  stage.dispatch("pointermove", { pointerId: 30, clientX: midCx + f, clientY: midCy - f });
}
flushRaf();
assert.equal(sent2.length, 0, "MUST emit ZERO IPC during 30 waypoint drag frames");
assert.notEqual(edgeE1.getAttribute("d"), origWpEdgeD, "live waypoint preview must update SVG path d");

// Escape cancels waypoint drag cleanly and restores original path!
window.dispatch("keydown", { code: "Escape", preventDefault() {} });
assert.equal(sent2.length, 0, "Escape cancel must emit ZERO commit");
assert.equal(edgeE1.getAttribute("d"), origWpEdgeD, "Escape cancel must restore original edge d");

// Re-drag midpoint handle and release to commit exact inserted waypoint.
const freshInsert = svg.querySelector('[data-edge-handle="insert"]');
const insX = Number(freshInsert.getAttribute("cx"));
const insY = Number(freshInsert.getAttribute("cy"));
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 31,
  clientX: insX,
  clientY: insY,
  target: freshInsert,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 31, clientX: insX + 18, clientY: insY - 22 });
flushRaf();
stage.dispatch("pointerup", { pointerId: 31, clientX: insX + 18, clientY: insY - 22 });
assert.deepEqual(sent2, [
  {
    type: "edge_waypoints_commit",
    edge_key: "e1",
    waypoints: [[Math.round(insX + 18), Math.round(insY - 22)]],
  },
]);
sent2.length = 0;

// Simulate Rust re-render with persisted `data-edge-waypoints`, verify solid handle renders, Shift-snaps to 8px, and dblclick deletes!
edgeE1.setAttribute("data-edge-waypoints", "258.0,108.0;280.0,160.0");
pushCommand2({ type: "update_peers", peers: [{ id: "ir_codec", x: 100, y: 100, w: 120, h: 60 }, { id: "desktop", x: 300, y: 150, w: 120, h: 60 }] });
await new Promise((r) => setTimeout(r, 10));
flushRaf();
const solidHandles = svg.querySelectorAll('[data-edge-handle="waypoint"]');
assert.equal(solidHandles.length, 2, "must render 2 solid waypoint handles");
stage.dispatch("dblclick", { target: solidHandles[0] });
assert.deepEqual(sent2, [
  {
    type: "edge_waypoints_commit",
    edge_key: "e1",
    waypoints: [[280, 160]],
  },
]);
sent2.length = 0;

// 11e. Window blur / focus / visibilitychange pause & resume CSS flow animations cleanly.
assert.equal(stage.getAttribute("data-studio-paused"), null, "focused visible stage must not be paused");
docFocused = false;
window.dispatch("blur", {});
assert.equal(stage.getAttribute("data-studio-paused"), "true", "window blur must pause SVG flow animations");
docFocused = true;
window.dispatch("focus", {});
assert.equal(stage.getAttribute("data-studio-paused"), null, "window focus must resume SVG flow animations");
docHidden = true;
document.dispatch("visibilitychange", {});
assert.equal(stage.getAttribute("data-studio-paused"), "true", "hidden document must pause SVG flow animations");
docHidden = false;
document.dispatch("visibilitychange", {});
assert.equal(stage.getAttribute("data-studio-paused"), null, "visible focused document must resume SVG flow animations");

// 11f. Zero-IPC code editor scroll sync and Tab / Shift+Tab 2-space indentation.
const codeHost = new MockElement("div", { "data-studio-code-host": "true" });
const codeGutter = new MockElement("div", { "data-studio-code-gutter": "true" });
const codePre = new MockElement("pre", { "data-studio-code-pre": "true" });
const codeTextarea = new MockElement("textarea", { "data-testid": "studio-ir-editor" });
codeTextarea.scrollTop = 144;
codeTextarea.scrollLeft = 36;
codeTextarea.value = "meta:\ntitle: demo";
codeTextarea.selectionStart = 6;
codeTextarea.selectionEnd = 6;
let inputEvents = 0;
codeTextarea.dispatchEvent = (ev) => {
  if (ev && ev.type === "input") inputEvents += 1;
};
codeHost.appendChild(codeGutter);
codeHost.appendChild(codePre);
codeHost.appendChild(codeTextarea);

document.dispatch("scroll", { target: codeTextarea });
assert.equal(codePre.scrollTop, 144, "scroll must mirror scrollTop to syntax highlight pre");
assert.equal(codePre.scrollLeft, 36, "scroll must mirror scrollLeft to syntax highlight pre");
assert.equal(codeGutter.scrollTop, 144, "scroll must mirror scrollTop to line-number gutter");

let tabPrevented = false;
document.dispatch("keydown", {
  key: "Tab",
  shiftKey: false,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  target: codeTextarea,
  preventDefault() { tabPrevented = true; },
});
assert.equal(tabPrevented, true, "Tab in IR editor must call preventDefault()");
assert.equal(codeTextarea.value, "meta:\n  title: demo", "Tab must insert 2 spaces");
assert.equal(codeTextarea.selectionStart, 8);
assert.equal(inputEvents, 1, "Tab indent must dispatch input event for Dioxus reactivity");

document.dispatch("keydown", {
  key: "Tab",
  shiftKey: true,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  target: codeTextarea,
  preventDefault() {},
});
assert.equal(codeTextarea.value, "meta:\ntitle: demo", "Shift+Tab must outdent 2 spaces");
assert.equal(codeTextarea.selectionStart, 6);
assert.equal(inputEvents, 2);

// Tab / Shift+Tab 2-space indent and synced scroll must also work in the highlighted Mermaid editor.
const mmdHost = new MockElement("div", { "data-studio-code-host": "true" });
const mmdGutter = new MockElement("div", { "data-studio-code-gutter": "true" });
const mmdPre = new MockElement("pre", { "data-studio-code-pre": "true" });
const mermaidTextarea = new MockElement("textarea", { "data-testid": "studio-mermaid-input" });
mermaidTextarea.scrollTop = 96;
mermaidTextarea.scrollLeft = 24;
mermaidTextarea.value = "flowchart TB\nA --> B";
mermaidTextarea.selectionStart = 13;
mermaidTextarea.selectionEnd = 13;
let mmdInputs = 0;
mermaidTextarea.dispatchEvent = (ev) => {
  if (ev && ev.type === "input") mmdInputs += 1;
};
mmdHost.appendChild(mmdGutter);
mmdHost.appendChild(mmdPre);
mmdHost.appendChild(mermaidTextarea);
document.dispatch("scroll", { target: mermaidTextarea });
assert.equal(mmdPre.scrollTop, 96, "Mermaid scroll must mirror scrollTop to syntax highlight pre");
assert.equal(mmdPre.scrollLeft, 24, "Mermaid scroll must mirror scrollLeft to syntax highlight pre");
assert.equal(mmdGutter.scrollTop, 96, "Mermaid scroll must mirror scrollTop to line-number gutter");
document.dispatch("keydown", {
  key: "Tab",
  shiftKey: false,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  target: mermaidTextarea,
  preventDefault() {},
});
assert.equal(mermaidTextarea.value, "flowchart TB\n  A --> B", "Tab in Mermaid textarea must insert 2 spaces");
assert.equal(mmdInputs, 1);
document.dispatch("keydown", {
  key: "Tab",
  shiftKey: true,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  target: mermaidTextarea,
  preventDefault() {},
});
assert.equal(mermaidTextarea.value, "flowchart TB\nA --> B", "Shift+Tab in Mermaid textarea must outdent 2 spaces");
assert.equal(mmdInputs, 2);

// 11b. Discrete `scroll_ir_line` synchronizes textarea, pre, and gutter scrollTop with zero IPC,
//      reads computed line-height dynamically for custom font sizes, and `schedule_ir_auto_apply`
//      coalesces rapid edits into a single debounced `ir_auto_apply_due`.
codeTextarea.clientHeight = 200;
const origDocQuery = document.querySelector;
const origGetComputedStyle = window.getComputedStyle;
window.getComputedStyle = (el) =>
  el === codeTextarea ? { lineHeight: "25px" } : (origGetComputedStyle ? origGetComputedStyle(el) : {});
document.querySelector = (sel) =>
  sel === '[data-testid="studio-ir-editor"]' ? codeTextarea : origDocQuery(sel);
sent2.length = 0;
pushCommand2({ type: "scroll_ir_line", line: 25 });
await new Promise((r) => setTimeout(r, 10));
flushRaf();
assert.equal(
  codeTextarea.scrollTop,
  Math.round((25 - 1) * 25 - 200 * 0.38),
  "scroll_ir_line must honor computed CSS lineHeight for custom code font sizes"
);
assert.equal(codePre.scrollTop, codeTextarea.scrollTop, "scroll_ir_line must mirror scrollTop to pre");
assert.equal(codeGutter.scrollTop, codeTextarea.scrollTop, "scroll_ir_line must mirror scrollTop to gutter");
assert.equal(sent2.length, 0, "scroll_ir_line must emit zero IPC back to Rust");
window.getComputedStyle = origGetComputedStyle;

pushCommand2({ type: "schedule_ir_auto_apply", seq: 1, delay_ms: 60 });
await new Promise((r) => setTimeout(r, 15));
pushCommand2({ type: "schedule_ir_auto_apply", seq: 2, delay_ms: 60 });
await new Promise((r) => setTimeout(r, 110));
assert.deepEqual(
  sent2,
  [{ type: "ir_auto_apply_due", seq: 2 }],
  "rapid schedule_ir_auto_apply calls must coalesce into one debounced event for the latest seq"
);
sent2.length = 0;
document.querySelector = origDocQuery;

// 11c. Shift+Drag marquee box-select and 60fps multi-node batch drag (zero per-frame IPC!).
sent2.length = 0;
pushCommand2({ type: "set_camera", camera: { zoom: 1.0, pan_x: 0.0, pan_y: 0.0 } });
pushCommand2({
  type: "update_peers",
  peers: [
    { id: "ir_codec", x: 100, y: 100, w: 120, h: 60 },
    { id: "desktop", x: 320, y: 100, w: 120, h: 60 },
    { id: "other_peer", x: 640, y: 340, w: 100, h: 60 },
  ],
});
await new Promise((r) => setTimeout(r, 10));

// Shift+Drag across ir_codec and desktop selects both with zero IPC during move.
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 71,
  clientX: 80,
  clientY: 80,
  shiftKey: true,
  target: stage,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 71, clientX: 460, clientY: 190, shiftKey: true });
flushRaf();
assert.equal(sent2.length, 0, "marquee pointermove must emit ZERO Rust IPC");
stage.dispatch("pointerup", { pointerId: 71, clientX: 460, clientY: 190, shiftKey: true });
assert.deepEqual(sent2, [{ type: "marquee_select", node_ids: ["ir_codec", "desktop"] }]);
sent2.length = 0;

// Sync multi-selection into viewport.js, then drag one of the selected nodes -> moves BOTH at 60fps.
pushCommand2({
  type: "set_selection",
  entity_id: "ir_codec",
  entity_kind: "node",
  selected_ids: ["ir_codec", "desktop"],
});
await new Promise((r) => setTimeout(r, 10));
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 72,
  clientX: 150,
  clientY: 130,
  target: nodeA,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 72, clientX: 190, clientY: 162 });
flushRaf();
assert.equal(sent2.length, 0, "multi-node drag pointermove must emit ZERO Rust IPC");
assert.equal(nodeA.getAttribute("transform"), "translate(40, 32)");
assert.equal(nodeB.getAttribute("transform"), "translate(40, 32)");
stage.dispatch("pointerup", { pointerId: 72, clientX: 190, clientY: 162 });
assert.deepEqual(sent2, [
  { type: "nodes_move_commit", node_ids: ["ir_codec", "desktop"], dx: 40, dy: 32 },
]);
sent2.length = 0;

// Shift+Click on a node without drag emits additive select_entity.
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 73,
  clientX: 150,
  clientY: 130,
  shiftKey: true,
  target: nodeA,
  preventDefault() {},
});
stage.dispatch("pointerup", { pointerId: 73, clientX: 150, clientY: 130, shiftKey: true });
assert.deepEqual(sent2, [
  { type: "select_entity", entity_id: "ir_codec", entity_kind: "node", additive: true },
]);
sent2.length = 0;

// 11d. Toggleable Pure-SVG Minimap bidirectional sync & drag-to-pan (zero per-frame IPC!).
const minimapSvg = new MockElement("svg", {
  "data-studio-minimap-svg": "true",
  "data-canvas-w": "1200",
  "data-canvas-h": "800",
});
minimapSvg.getBoundingClientRect = () => ({ left: 600, top: 450, width: 180, height: 120 });
const minimapVp = new MockElement("rect", {
  "data-minimap-viewport": "true",
  x: "0",
  y: "0",
  width: "100",
  height: "100",
});
minimapSvg.appendChild(minimapVp);
stage.appendChild(minimapSvg);

// Main camera update immediately updates minimap blue viewport rect with zero IPC.
pushCommand2({ type: "set_camera", camera: { zoom: 1.5, pan_x: -150, pan_y: -90 } });
await new Promise((r) => setTimeout(r, 10));
assert.equal(Number(minimapVp.getAttribute("x")), 100);
assert.equal(Number(minimapVp.getAttribute("y")), 60);
assert.equal(sent2.length, 0, "minimap sync from main camera must emit zero IPC");

// Dragging on minimap moves main camera in rAF with zero IPC during move and commits once on release.
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 88,
  clientX: 690,
  clientY: 510,
  target: minimapSvg,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 88, clientX: 735, clientY: 540 });
flushRaf();
assert.equal(sent2.length, 0, "minimap pointermove must emit ZERO Rust IPC");
assert.ok(transformEl.style.transform.startsWith("matrix(1.5000,"), "minimap drag must preserve zoom");
stage.dispatch("pointerup", { pointerId: 88, clientX: 735, clientY: 540 });
assert.equal(sent2.length, 1, "minimap release must emit single viewport_commit");
assert.equal(sent2[0].type, "viewport_commit");
assert.equal(sent2[0].zoom, 1.5);
sent2.length = 0;

// 11e. Stage 8: macOS Ctrl+Click guard, Text-node hit normalization, 4-side node port
//      drag-to-connect & drag-to-new-node, click-to-connect mode, and edge endpoint reconnect/disconnect!
pushCommand2({ type: "set_camera", camera: { zoom: 1.0, pan_x: 0.0, pan_y: 0.0 } });
pushCommand2({
  type: "update_peers",
  peers: [
    { id: "ir_codec", x: 100, y: 100, w: 120, h: 60 },
    { id: "desktop", x: 320, y: 150, w: 120, h: 60 },
    { id: "isolated", x: 600, y: 100, w: 100, h: 60 },
  ],
});
await new Promise((r) => setTimeout(r, 10));
sent2.length = 0;

// 11e-1. macOS Ctrl+Click (button=0, ctrlKey=true) must NOT start drag/pan or emit select_entity on pointerup.
stage.dispatch("pointerdown", {
  button: 0,
  ctrlKey: true,
  pointerId: 90,
  clientX: 250,
  clientY: 180,
  target: nodeA,
  preventDefault() {},
});
stage.dispatch("pointerup", { pointerId: 90, clientX: 250, clientY: 180 });
assert.equal(sent2.length, 0, "macOS Ctrl+Click must never trigger drag or select_entity on pointerup");

// 11e-2. Text node (nodeType === 3) inside <g data-node> must resolve to parent node on contextmenu + report exact svg coords.
const textChild = { nodeType: 3, parentElement: nodeA, parentNode: nodeA };
stage.dispatch("contextmenu", {
  button: 2,
  clientX: 260,
  clientY: 180,
  target: textChild,
  preventDefault() {},
});
assert.deepEqual(sent2, [
  {
    type: "context_menu_request",
    client_x: 260,
    client_y: 180,
    svg_x: 160,
    svg_y: 130,
    entity_id: "ir_codec",
    entity_kind: "node",
  },
]);
sent2.length = 0;

// 11e-3. Hovering a node renders 4 connection ports; dragging right port onto `desktop` across 25 frames
//        emits ZERO per-frame IPC and commits `connect_nodes_commit` on pointerup.
stage.dispatch("pointermove", { pointerId: 91, clientX: 250, clientY: 180, target: nodeA });
const portsLayer = svg.querySelector("[data-studio-node-ports]");
assert.ok(portsLayer, "hovering a node must render 4-side node connection ports");
const rightPort = portsLayer.querySelector('[data-node-port="right"]');
assert.ok(rightPort, "must render right port handle on hovered node");

stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 92,
  clientX: 320, // stage.left(100) + port.x(220)
  clientY: 180, // stage.top(50) + port.y(130)
  target: rightPort,
  preventDefault() {},
});
for (let f = 1; f <= 25; f++) {
  const frac = f / 25;
  // Drag from (220, 130) to desktop left edge (320, 180) -> clientX = 100 + x, clientY = 50 + y
  stage.dispatch("pointermove", {
    pointerId: 92,
    clientX: 320 + 100 * frac,
    clientY: 180 + 50 * frac,
  });
}
flushRaf();
assert.equal(sent2.length, 0, "port drag pointermove MUST emit ZERO Rust IPC");
const previewLayer = svg.querySelector("[data-studio-connect-preview]");
assert.ok(previewLayer && previewLayer.querySelector(".specdraw-connect-wire"), "must draw live orthogonal connect wire");
assert.ok(previewLayer.querySelector(".specdraw-connect-snap"), "must draw target node magnetic snap ring");
stage.dispatch("pointerup", { pointerId: 92, clientX: 420, clientY: 230 });
assert.deepEqual(sent2, [
  {
    type: "connect_nodes_commit",
    from_id: "ir_codec",
    to_id: "desktop",
    from_side: "right",
    to_side: "left",
  },
]);
sent2.length = 0;

// 11e-4. Dragging a port onto empty canvas (>= 48px away) shows new-node ghost & commits `connect_to_new_node_commit`.
stage.dispatch("pointermove", { pointerId: 93, clientX: 250, clientY: 180, target: nodeA });
const bottomPort = svg.querySelector('[data-node-port="bottom"]');
assert.ok(bottomPort, "must render bottom port handle");
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 94,
  clientX: 260, // stage.left(100) + 160
  clientY: 210, // stage.top(50) + 160
  target: bottomPort,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 94, clientX: 260, clientY: 360 }); // svg (160, 310), dist=150 >= 48
flushRaf();
assert.equal(sent2.length, 0, "drag-to-new-node pointermove MUST emit ZERO IPC");
assert.ok(
  svg.querySelector(".specdraw-connect-new-hint"),
  "dragging >= 48px into empty canvas must show ghost new-node box"
);
stage.dispatch("pointerup", { pointerId: 94, clientX: 260, clientY: 360 });
assert.deepEqual(sent2, [
  {
    type: "connect_to_new_node_commit",
    from_id: "ir_codec",
    svg_x: 160,
    svg_y: 310,
    from_side: "bottom",
  },
]);
sent2.length = 0;

// 11e-5. Click-to-connect mode (`start_connect_mode`): live wire follows cursor with 0 IPC, click commits; Esc/right-click cancels.
pushCommand2({ type: "start_connect_mode", from_id: "ir_codec", from_side: "right" });
await new Promise((r) => setTimeout(r, 10));
assert.equal(stage.getAttribute("data-studio-connect-mode"), "true");
for (let f = 1; f <= 15; f++) {
  stage.dispatch("pointermove", { pointerId: 95, clientX: 350 + f * 5, clientY: 220 });
}
flushRaf();
assert.equal(sent2.length, 0, "connect mode pointermove MUST emit ZERO IPC");
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 95,
  clientX: 460, // inside desktop (x: 320..440 -> client 420..540)
  clientY: 230, // inside desktop (y: 150..210 -> client 200..260)
  target: nodeB,
  preventDefault() {},
});
assert.equal(stage.getAttribute("data-studio-connect-mode"), null, "connect mode must exit after target click");
assert.equal(sent2.length, 1);
assert.equal(sent2[0].type, "connect_nodes_commit");
assert.equal(sent2[0].from_id, "ir_codec");
assert.equal(sent2[0].to_id, "desktop");
sent2.length = 0;

// Right-click during connect mode cancels without opening a context menu.
pushCommand2({ type: "start_connect_mode", from_id: "ir_codec" });
await new Promise((r) => setTimeout(r, 10));
stage.dispatch("contextmenu", { button: 2, clientX: 300, clientY: 200, target: stage, preventDefault() {} });
assert.equal(stage.getAttribute("data-studio-connect-mode"), null, "right-click must cancel connect mode");
assert.equal(sent2.length, 0, "cancelling connect mode via right-click must emit ZERO IPC");

// 11e-6. Selected edge renders `from`/`to` endpoint handles: drag `to` onto `isolated` -> `reconnect_edge_commit`;
//        drag `to` far into empty space (>= 32px from any node) -> red disconnect wire & `disconnect_edge_commit`.
pushCommand2({ type: "set_selection", entity_id: "e1", entity_kind: "edge" });
await new Promise((r) => setTimeout(r, 10));
const toEndpoint = svg.querySelector('[data-edge-handle="endpoint"][data-edge-end="to"]');
const allEndpoints = svg.querySelectorAll('[data-edge-handle="endpoint"]');
assert.equal(allEndpoints.length, 2, "selected edge must render both from & to endpoint handles");
const toEp = allEndpoints.find((el) => el.getAttribute("data-edge-end") === "to");
assert.ok(toEp, "selected edge must render draggable `to` endpoint handle");
assert.equal(toEndpoint, null); // MockElement matchesSingle handles single attribute selector

// Drag `to` endpoint onto `isolated` (x: 600..700, y: 100..160 -> client 700..800, 150..210).
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 96,
  clientX: 400,
  clientY: 230,
  target: toEp,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 96, clientX: 720, clientY: 180 });
flushRaf();
assert.equal(sent2.length, 0, "endpoint reconnect drag MUST emit ZERO per-frame IPC");
stage.dispatch("pointerup", { pointerId: 96, clientX: 720, clientY: 180 });
assert.deepEqual(sent2, [
  {
    type: "reconnect_edge_commit",
    edge_key: "e1",
    end: "to",
    new_node_id: "isolated",
  },
]);
sent2.length = 0;

// Drag `to` endpoint into empty space (svg 400, 420 -> > 200px from every node) -> red disconnect preview & commit!
const freshToEp = svg
  .querySelectorAll('[data-edge-handle="endpoint"]')
  .find((el) => el.getAttribute("data-edge-end") === "to");
stage.dispatch("pointerdown", {
  button: 0,
  pointerId: 97,
  clientX: 400,
  clientY: 230,
  target: freshToEp,
  preventDefault() {},
});
stage.dispatch("pointermove", { pointerId: 97, clientX: 500, clientY: 470 });
flushRaf();
assert.equal(sent2.length, 0, "endpoint disconnect drag MUST emit ZERO per-frame IPC");
assert.ok(
  svg.querySelector(".specdraw-connect-disconnect-ring"),
  "dragging endpoint >= 32px into empty space must show red disconnect indicator"
);
stage.dispatch("pointerup", { pointerId: 97, clientX: 500, clientY: 470 });
assert.deepEqual(sent2, [{ type: "disconnect_edge_commit", edge_key: "e1" }]);
sent2.length = 0;

// 12. Unmount cleanup via guarded MutationObserver.
stage.isConnected = false;
observerCb([{ removedNodes: [stage] }]);
await runPromise2;
assert.equal(stage.listeners.get("pointermove")?.size || 0, 0, "must remove pointermove listener on unmount");
assert.equal(window.listeners.get("focus")?.size || 0, 0, "must remove window focus listener on unmount");
assert.equal(docListeners.get("visibilitychange")?.size || 0, 0, "must remove visibilitychange listener on unmount");
assert.equal(docListeners.get("scroll")?.size || 0, 0, "must remove document scroll listener on unmount");
assert.equal(docListeners.get("keydown")?.size || 0, 0, "must remove document keydown listener on unmount");

console.log("PASS: viewport.js singleton guard, free 1px drag, same-edge guides, live-edge rubber-band, Escape cancel, hover focus, sequence lock, and zero-IPC verified.");
