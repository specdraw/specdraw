export async function run(dioxus) {
  const init = await dioxus.recv();
  if (!init || init.type !== "init") return;

  const stage = document.querySelector(`[data-studio-stage="${init.stage_id}"]`);
  if (!stage) return;
  const transformEl = stage.querySelector("[data-studio-transform]");
  if (!transformEl) return;

  // Defensive singleton guard: if re-initialized on the same stage, tear down any prior instance immediately.
  if (typeof stage.__darchViewportCleanup === "function") {
    stage.__darchViewportCleanup();
  }

  const MIN_ZOOM = 0.15;
  const MAX_ZOOM = 4.0;
  const CLICK_THRESHOLD_PX = 3.0;
  const WHEEL_COMMIT_MS = 180;
  const RESIZE_DEBOUNCE_MS = 100;
  const CORNER_RADIUS = 8.0;
  const SHIFT_GRID_STEP = 8.0;

  let camera = {
    zoom: clamp(Number(init.camera?.zoom) || 1.0, MIN_ZOOM, MAX_ZOOM),
    pan_x: Number(init.camera?.pan_x) || 0.0,
    pan_y: Number(init.camera?.pan_y) || 0.0,
  };
  let gridStep = Number.isFinite(Number(init.grid_step)) ? Number(init.grid_step) : 1.0;
  let snapTol = Number.isFinite(Number(init.snap_tol)) ? Number(init.snap_tol) : 4.5;
  let peers = Array.isArray(init.peers) ? init.peers : [];
  let selectedEntity = { id: null, kind: null };

  let active = null; // { mode: "pan" | "drag", pointerId, startX, startY, moved, ... }
  let hoveredNodeId = null;
  let rafId = null;
  let wheelTimer = null;
  let resizeTimer = null;
  let lastStageW = 0;
  let lastStageH = 0;
  let spaceHeld = false;
  let stopped = false;

  function clamp(v, lo, hi) {
    return Math.min(Math.max(v, lo), hi);
  }

  function snapGrid(delta, step) {
    const s = step !== undefined ? step : gridStep;
    return s > 1 ? Math.round(delta / s) * s : Math.round(delta);
  }

  function applyTransform() {
    transformEl.style.transform = `matrix(${camera.zoom.toFixed(4)}, 0, 0, ${camera.zoom.toFixed(4)}, ${camera.pan_x.toFixed(2)}, ${camera.pan_y.toFixed(2)})`;
  }

  function getSvg() {
    return transformEl.querySelector("svg");
  }

  function getDiagramKind(svg) {
    return svg ? svg.getAttribute("data-diagram-kind") || "" : "";
  }

  function queryAll(root, selector) {
    if (!root || typeof root.querySelectorAll !== "function") return [];
    return Array.from(root.querySelectorAll(selector));
  }

  function addClass(el, cls) {
    if (!el) return;
    if (el.classList && typeof el.classList.add === "function") {
      el.classList.add(cls);
      return;
    }
    const cur = (el.getAttribute("class") || "").split(/\s+/).filter(Boolean);
    if (!cur.includes(cls)) {
      cur.push(cls);
      el.setAttribute("class", cur.join(" "));
    }
  }

  function removeClass(el, cls) {
    if (!el) return;
    if (el.classList && typeof el.classList.remove === "function") {
      el.classList.remove(cls);
      return;
    }
    const cur = (el.getAttribute("class") || "").split(/\s+/).filter((c) => c && c !== cls);
    if (cur.length === 0) el.removeAttribute("class");
    else el.setAttribute("class", cur.join(" "));
  }

  function ensureGuidesLayer() {
    const svg = getSvg();
    if (!svg) return null;
    let layer = svg.querySelector("[data-studio-guides]");
    if (!layer) {
      layer = document.createElementNS("http://www.w3.org/2000/svg", "g");
      layer.setAttribute("data-studio-guides", "true");
      layer.setAttribute("pointer-events", "none");
      svg.appendChild(layer);
    }
    return layer;
  }

  function clearGuides() {
    const svg = getSvg();
    const layer = svg ? svg.querySelector("[data-studio-guides]") : null;
    if (layer) {
      while (layer.firstChild) layer.removeChild(layer.firstChild);
    }
  }

  function renderGuides(guides) {
    const layer = ensureGuidesLayer();
    if (!layer) return;
    while (layer.firstChild) layer.removeChild(layer.firstChild);
    for (const g of guides) {
      const line = document.createElementNS("http://www.w3.org/2000/svg", "line");
      if (g.orientation === "vertical") {
        line.setAttribute("x1", g.position.toFixed(1));
        line.setAttribute("x2", g.position.toFixed(1));
        line.setAttribute("y1", g.span_start.toFixed(1));
        line.setAttribute("y2", g.span_end.toFixed(1));
      } else {
        line.setAttribute("x1", g.span_start.toFixed(1));
        line.setAttribute("x2", g.span_end.toFixed(1));
        line.setAttribute("y1", g.position.toFixed(1));
        line.setAttribute("y2", g.position.toFixed(1));
      }
      line.setAttribute("stroke", "#2563eb");
      line.setAttribute("stroke-width", "1.25");
      line.setAttribute("stroke-dasharray", "4 3");
      layer.appendChild(line);
    }
  }

  function computeSnappedDrag(targetBox, nodeId, rawDx, rawDy, lockY, shiftHeld, altHeld) {
    const effRawDy = lockY ? 0 : rawDy;
    const axisStep = shiftHeld ? SHIFT_GRID_STEP : gridStep;
    if (altHeld || !targetBox || snapTol <= 0) {
      return {
        dx: altHeld ? Math.round(rawDx) : snapGrid(rawDx, axisStep),
        dy: lockY ? 0 : altHeld ? Math.round(effRawDy) : snapGrid(effRawDy, axisStep),
        guides: [],
      };
    }
    const candX = targetBox.x + rawDx;
    const candY = targetBox.y + effRawDy;
    const tXs = [candX, candX + targetBox.w * 0.5, candX + targetBox.w];
    const tYs = [candY, candY + targetBox.h * 0.5, candY + targetBox.h];
    // Zoom-compensated tolerance so alignment guides feel light and never sticky across zoom levels.
    const effTol = clamp(snapTol / Math.max(camera.zoom, 0.4), 2.5, 6.0);

    let bestX = null;
    let bestY = null;
    for (const peer of peers) {
      if (peer.id === nodeId || peer.id === `${nodeId}_footer`) continue;
      // Same-edge / same-center alignment ONLY (left↔left, center↔center, right↔right)
      // so guides never magnetically pull adjacent cards into 0px collisions.
      const pXs = [peer.x, peer.x + peer.w * 0.5, peer.x + peer.w];
      for (let k = 0; k < 3; k++) {
        const diff = pXs[k] - tXs[k];
        const err = Math.abs(diff);
        if (err <= effTol && (!bestX || err < bestX.err)) {
          bestX = { err, diff, pos: pXs[k], minY: Math.min(peer.y, candY), maxY: Math.max(peer.y + peer.h, candY + targetBox.h) };
        }
      }
      if (!lockY) {
        const pYs = [peer.y, peer.y + peer.h * 0.5, peer.y + peer.h];
        for (let k = 0; k < 3; k++) {
          const diff = pYs[k] - tYs[k];
          const err = Math.abs(diff);
          if (err <= effTol && (!bestY || err < bestY.err)) {
            bestY = { err, diff, pos: pYs[k], minX: Math.min(peer.x, candX), maxX: Math.max(peer.x + peer.w, candX + targetBox.w) };
          }
        }
      }
    }

    const guides = [];
    const dx = bestX ? Math.round(rawDx + bestX.diff) : snapGrid(rawDx, axisStep);
    if (bestX) {
      guides.push({
        orientation: "vertical",
        position: bestX.pos,
        span_start: bestX.minY - 12,
        span_end: bestX.maxY + 12,
      });
    }
    const dy = lockY ? 0 : bestY ? Math.round(effRawDy + bestY.diff) : snapGrid(effRawDy, axisStep);
    if (bestY && !lockY) {
      guides.push({
        orientation: "horizontal",
        position: bestY.pos,
        span_start: bestY.minX - 12,
        span_end: bestY.maxX + 12,
      });
    }
    return { dx, dy, guides };
  }

  // =========================================================================
  // Live 60fps Orthogonal / Mindmap / Sequence Edge Rubber-Banding Helpers
  // =========================================================================

  function lookupEndpointBox(svg, endpointId) {
    const peer = peers.find((p) => p.id === endpointId);
    if (peer) return peer;
    if (endpointId && endpointId.startsWith("layer:") && svg) {
      const layerId = endpointId.slice(6);
      const layerEl = queryAll(svg, "[data-layer]").find((el) => el.getAttribute("data-layer") === layerId);
      if (layerEl) {
        const x = Number(layerEl.getAttribute("x"));
        const y = Number(layerEl.getAttribute("y"));
        const w = Number(layerEl.getAttribute("width"));
        const h = Number(layerEl.getAttribute("height"));
        if ([x, y, w, h].every(Number.isFinite)) {
          return { id: endpointId, x, y, w, h };
        }
      }
    }
    return null;
  }

  function simplifyOrthogonal(pts) {
    const out = [];
    for (const p of pts) {
      if (out.length > 0) {
        const prev = out[out.length - 1];
        if (Math.abs(prev.x - p.x) < 0.5 && Math.abs(prev.y - p.y) < 0.5) continue;
      }
      out.push(p);
      while (out.length >= 3) {
        const a = out[out.length - 3];
        const b = out[out.length - 2];
        const c = out[out.length - 1];
        const sameX = Math.abs(a.x - b.x) < 0.5 && Math.abs(b.x - c.x) < 0.5;
        const sameY = Math.abs(a.y - b.y) < 0.5 && Math.abs(b.y - c.y) < 0.5;
        if (sameX || sameY) {
          out.splice(out.length - 2, 1);
        } else {
          break;
        }
      }
    }
    return out;
  }

  function roundedOrthogonalSvgPath(rawPts) {
    const pts = simplifyOrthogonal(rawPts);
    if (pts.length === 0) return { d: "", midX: 0, midY: 0 };
    if (pts.length === 1) return { d: `M ${pts[0].x.toFixed(1)} ${pts[0].y.toFixed(1)}`, midX: pts[0].x, midY: pts[0].y };

    let d = `M ${pts[0].x.toFixed(1)} ${pts[0].y.toFixed(1)}`;
    for (let i = 1; i < pts.length - 1; i++) {
      const prev = pts[i - 1];
      const cur = pts[i];
      const next = pts[i + 1];
      const len1 = Math.hypot(cur.x - prev.x, cur.y - prev.y);
      const len2 = Math.hypot(next.x - cur.x, next.y - cur.y);
      const r = Math.min(CORNER_RADIUS, len1 * 0.45, len2 * 0.45);
      if (r < 0.8) {
        d += ` L ${cur.x.toFixed(1)} ${cur.y.toFixed(1)}`;
      } else {
        const ax = cur.x - ((cur.x - prev.x) / len1) * r;
        const ay = cur.y - ((cur.y - prev.y) / len1) * r;
        const bx = cur.x + ((next.x - cur.x) / len2) * r;
        const by = cur.y + ((next.y - cur.y) / len2) * r;
        d += ` L ${ax.toFixed(1)} ${ay.toFixed(1)} Q ${cur.x.toFixed(1)} ${cur.y.toFixed(1)} ${bx.toFixed(1)} ${by.toFixed(1)}`;
      }
    }
    const last = pts[pts.length - 1];
    d += ` L ${last.x.toFixed(1)} ${last.y.toFixed(1)}`;

    // Pick geometric midpoint along total Manhattan path length for label tracking.
    let totalLen = 0;
    const segLens = [];
    for (let i = 0; i < pts.length - 1; i++) {
      const l = Math.hypot(pts[i + 1].x - pts[i].x, pts[i + 1].y - pts[i].y);
      segLens.push(l);
      totalLen += l;
    }
    let half = totalLen * 0.5;
    let midX = (pts[0].x + last.x) * 0.5;
    let midY = (pts[0].y + last.y) * 0.5;
    for (let i = 0; i < segLens.length; i++) {
      if (half <= segLens[i] && segLens[i] > 0.01) {
        const t = half / segLens[i];
        midX = pts[i].x + (pts[i + 1].x - pts[i].x) * t;
        midY = pts[i].y + (pts[i + 1].y - pts[i].y) * t;
        break;
      }
      half -= segLens[i];
    }
    return { d, midX, midY };
  }

  function portOnSide(box, side) {
    const cx = box.x + box.w * 0.5;
    const cy = box.y + box.h * 0.5;
    if (side === "top") return { x: cx, y: box.y };
    if (side === "bottom") return { x: cx, y: box.y + box.h };
    if (side === "left") return { x: box.x, y: cy };
    return { x: box.x + box.w, y: cy };
  }

  function buildLiveOrthogonalPath(fromBox, toBox) {
    const fcx = fromBox.x + fromBox.w * 0.5;
    const fcy = fromBox.y + fromBox.h * 0.5;
    const tcx = toBox.x + toBox.w * 0.5;
    const tcy = toBox.y + toBox.h * 0.5;
    const dx = tcx - fcx;
    const dy = tcy - fcy;

    const verticalGap = Math.max(toBox.y - (fromBox.y + fromBox.h), fromBox.y - (toBox.y + toBox.h));
    const horizontalGap = Math.max(toBox.x - (fromBox.x + fromBox.w), fromBox.x - (toBox.x + toBox.w));

    let fromSide;
    let toSide;
    if (verticalGap >= horizontalGap && Math.abs(dy) > 4) {
      fromSide = dy >= 0 ? "bottom" : "top";
      toSide = dy >= 0 ? "top" : "bottom";
    } else if (Math.abs(dx) > 4) {
      fromSide = dx >= 0 ? "right" : "left";
      toSide = dx >= 0 ? "left" : "right";
    } else {
      fromSide = dy >= 0 ? "bottom" : "top";
      toSide = dy >= 0 ? "top" : "bottom";
    }

    const p0 = portOnSide(fromBox, fromSide);
    const p1 = portOnSide(toBox, toSide);
    let pts;
    if (fromSide === "bottom" || fromSide === "top") {
      const midY = (p0.y + p1.y) * 0.5;
      pts = [p0, { x: p0.x, y: midY }, { x: p1.x, y: midY }, p1];
    } else {
      const midX = (p0.x + p1.x) * 0.5;
      pts = [p0, { x: midX, y: p0.y }, { x: midX, y: p1.y }, p1];
    }
    return roundedOrthogonalSvgPath(pts);
  }

  function buildLiveMindmapBranchPath(parentBox, childBox, depth) {
    let left;
    if (childBox.x >= parentBox.x + parentBox.w - 4) {
      left = false;
    } else if (childBox.x + childBox.w <= parentBox.x + 4) {
      left = true;
    } else {
      left = childBox.x + childBox.w * 0.5 < parentBox.x + parentBox.w * 0.5;
    }
    const x0 = left ? parentBox.x : parentBox.x + parentBox.w;
    const y0 = parentBox.y + parentBox.h * 0.5;
    const x1 = left ? childBox.x + childBox.w : childBox.x;
    const y1 = childBox.y + childBox.h * 0.5;
    const dx = x1 - x0;
    const cx1 = x0 + dx * 0.48;
    const cx2 = x0 + dx * 0.56;
    if (depth === 1) {
      const hs = 3.2;
      const he = 1.2;
      return `M ${x0.toFixed(1)} ${(y0 - hs).toFixed(1)} C ${cx1.toFixed(1)} ${(y0 - hs).toFixed(1)}, ${cx2.toFixed(1)} ${(y1 - he).toFixed(1)}, ${x1.toFixed(1)} ${(y1 - he).toFixed(1)} L ${x1.toFixed(1)} ${(y1 + he).toFixed(1)} C ${cx2.toFixed(1)} ${(y1 + he).toFixed(1)}, ${cx1.toFixed(1)} ${(y0 + hs).toFixed(1)}, ${x0.toFixed(1)} ${(y0 + hs).toFixed(1)} Z`;
    }
    return `M ${x0.toFixed(1)} ${y0.toFixed(1)} C ${cx1.toFixed(1)} ${y0.toFixed(1)}, ${cx2.toFixed(1)} ${y1.toFixed(1)}, ${x1.toFixed(1)} ${y1.toFixed(1)}`;
  }

  function parseHorizontalLineD(d) {
    const m = String(d || "").match(/^M\s*(-?[\d.]+)\s+(-?[\d.]+)\s+L\s*(-?[\d.]+)\s+(-?[\d.]+)$/i);
    if (!m) return null;
    return { x1: Number(m[1]), y: Number(m[2]), x2: Number(m[3]) };
  }

  function collectLiveDragAttachments(svg, nodeId, diagramKind) {
    const res = {
      extraNodeEls: [],
      edges: [],
      branches: [],
      seqLifelines: [],
      seqActivations: [],
      seqMsgs: [],
    };
    if (!svg) return res;

    // Sequence diagram: gather paired header/footer box, lifeline, activations, and horizontal messages.
    if (diagramKind === "sequence") {
      for (const el of queryAll(svg, "[data-node]")) {
        const nid = el.getAttribute("data-node");
        if (nid === nodeId || nid === `${nodeId}_footer`) {
          res.extraNodeEls.push({ el, origTransform: el.getAttribute("transform") });
        }
      }
      for (const el of queryAll(svg, "[data-seq-lifeline]")) {
        if (el.getAttribute("data-seq-lifeline") === nodeId) {
          res.seqLifelines.push({ el, origTransform: el.getAttribute("transform") });
        }
      }
      for (const el of queryAll(svg, "[data-seq-activation]")) {
        if (el.getAttribute("data-seq-activation") === nodeId) {
          res.seqActivations.push({ el, origTransform: el.getAttribute("transform") });
        }
      }

      const seqMap = new Map();
      const ensureSeq = (key, fromId, toId) => {
        let rec = seqMap.get(key);
        if (!rec) {
          rec = { key, fromId, toId, isSelf: fromId === toId, paths: [], arrows: [], labels: [], origLine: null };
          seqMap.set(key, rec);
        }
        return rec;
      };
      for (const el of queryAll(svg, "[data-from], [data-to]")) {
        const fromId = el.getAttribute("data-from");
        const toId = el.getAttribute("data-to");
        if (fromId !== nodeId && toId !== nodeId) continue;
        const labelKey = el.getAttribute("data-edge-label");
        const arrowKey = el.getAttribute("data-seq-arrow");
        const edgeKey = el.getAttribute("data-edge") || el.getAttribute("data-edge-pulse");
        if (labelKey) {
          const rec = ensureSeq(labelKey, fromId, toId);
          rec.labels.push({ el, origTransform: el.getAttribute("transform") });
        } else if (arrowKey) {
          const rec = ensureSeq(arrowKey, fromId, toId);
          rec.arrows.push({
            el,
            tag: String(el.tagName || el.tag || "").toLowerCase(),
            origPoints: el.getAttribute("points"),
            origTransform: el.getAttribute("transform"),
          });
        } else if (edgeKey) {
          const rec = ensureSeq(edgeKey, fromId, toId);
          const origD = el.getAttribute("d") || "";
          if (!rec.origLine && el.getAttribute("data-seq-msg") === "true") {
            rec.origLine = parseHorizontalLineD(origD);
          }
          rec.paths.push({ el, origD, origTransform: el.getAttribute("transform") });
        }
      }
      res.seqMsgs = Array.from(seqMap.values());
      return res;
    }

    // Mindmap Bezier branches.
    for (const el of queryAll(svg, "[data-branch-from], [data-branch-to]")) {
      const fromId = el.getAttribute("data-branch-from");
      const toId = el.getAttribute("data-branch-to");
      if (fromId !== nodeId && toId !== nodeId) continue;
      const otherId = fromId === nodeId ? toId : fromId;
      const otherBox = lookupEndpointBox(svg, otherId);
      if (!otherBox) continue;
      res.branches.push({
        el,
        fromId,
        toId,
        depth: Number(el.getAttribute("data-branch-depth")) || 2,
        dir: el.getAttribute("data-branch-dir") || "right",
        otherBox,
        origD: el.getAttribute("d") || "",
      });
    }

    // Routed orthogonal edges (arch, flowchart, class, er, state, mindmap relations).
    const edgeMap = new Map();
    const ensureEdge = (key, fromId, toId) => {
      let rec = edgeMap.get(key);
      if (!rec) {
        const isSelf = fromId === toId;
        const otherId = fromId === nodeId ? toId : fromId;
        const otherBox = isSelf ? null : lookupEndpointBox(svg, otherId);
        rec = { key, fromId, toId, isSelf, otherBox, paths: [], labels: [] };
        edgeMap.set(key, rec);
      }
      return rec;
    };

    for (const el of queryAll(svg, "[data-from], [data-to]")) {
      const fromId = el.getAttribute("data-from");
      const toId = el.getAttribute("data-to");
      if (fromId !== nodeId && toId !== nodeId) continue;
      const labelKey = el.getAttribute("data-edge-label");
      const haloKey = el.getAttribute("data-edge-halo");
      const pulseKey = el.getAttribute("data-edge-pulse");
      const edgeKey = el.getAttribute("data-edge");
      if (labelKey) {
        const rec = ensureEdge(labelKey, fromId, toId);
        rec.labels.push({
          el,
          origCx: Number(el.getAttribute("data-label-cx")) || 0,
          origCy: Number(el.getAttribute("data-label-cy")) || 0,
          origTransform: el.getAttribute("transform"),
        });
      } else if (haloKey || pulseKey || edgeKey) {
        const key = haloKey || pulseKey || edgeKey;
        const rec = ensureEdge(key, fromId, toId);
        rec.paths.push({
          el,
          origD: el.getAttribute("d") || "",
          origTransform: el.getAttribute("transform"),
        });
      }
    }

    res.edges = Array.from(edgeMap.values()).filter((e) => e.isSelf || e.otherBox);
    return res;
  }

  function applyLiveDragFrame(drag) {
    const dx = drag.snappedDx;
    const dy = drag.snappedDy;
    const att = drag.attachments;

    if (drag.diagramKind === "sequence" && att) {
      for (const item of att.extraNodeEls) {
        item.el.setAttribute("transform", `translate(${dx}, 0)`);
      }
      for (const item of att.seqLifelines) {
        item.el.setAttribute("transform", `translate(${dx}, 0)`);
      }
      for (const item of att.seqActivations) {
        item.el.setAttribute("transform", `translate(${dx}, 0)`);
      }
      for (const msg of att.seqMsgs) {
        if (msg.isSelf) {
          for (const p of msg.paths) p.el.setAttribute("transform", `translate(${dx}, 0)`);
          for (const a of msg.arrows) a.el.setAttribute("transform", `translate(${dx}, 0)`);
          for (const l of msg.labels) l.el.setAttribute("transform", `translate(${dx}, 0)`);
          continue;
        }
        if (!msg.origLine) continue;
        const origDir = msg.origLine.x2 >= msg.origLine.x1 ? 1 : -1;
        const origTipX = msg.origLine.x2 + origDir * 3.0;
        const newX1 = msg.fromId === drag.nodeId ? msg.origLine.x1 + dx : msg.origLine.x1;
        const newTipX = msg.toId === drag.nodeId ? origTipX + dx : origTipX;
        const dir = newTipX >= newX1 ? 1 : -1;
        const newLineX2 = newTipX - dir * 3.0;
        const y = msg.origLine.y;
        const newD = `M ${newX1.toFixed(1)} ${y.toFixed(1)} L ${newLineX2.toFixed(1)} ${y.toFixed(1)}`;
        for (const p of msg.paths) p.el.setAttribute("d", newD);
        const bx = newTipX - dir * 9.0;
        for (const a of msg.arrows) {
          if (a.tag === "polyline") {
            a.el.setAttribute("points", `${bx.toFixed(1)},${(y - 4.5).toFixed(1)} ${newTipX.toFixed(1)},${y.toFixed(1)} ${bx.toFixed(1)},${(y + 4.5).toFixed(1)}`);
          } else {
            a.el.setAttribute("points", `${newTipX.toFixed(1)},${y.toFixed(1)} ${bx.toFixed(1)},${(y - 4.5).toFixed(1)} ${bx.toFixed(1)},${(y + 4.5).toFixed(1)}`);
          }
        }
        const labelDx = (newX1 + newTipX) * 0.5 - (msg.origLine.x1 + origTipX) * 0.5;
        for (const l of msg.labels) {
          l.el.setAttribute("transform", `translate(${labelDx.toFixed(1)}, 0)`);
        }
      }
      return;
    }

    drag.nodeEl.setAttribute("transform", `translate(${dx}, ${dy})`);
    if (!drag.targetBox || !att) return;

    const movingBox = {
      id: drag.nodeId,
      x: drag.targetBox.x + dx,
      y: drag.targetBox.y + dy,
      w: drag.targetBox.w,
      h: drag.targetBox.h,
    };

    for (const br of att.branches) {
      const parentBox = br.fromId === drag.nodeId ? movingBox : br.otherBox;
      const childBox = br.toId === drag.nodeId ? movingBox : br.otherBox;
      br.el.setAttribute("d", buildLiveMindmapBranchPath(parentBox, childBox, br.depth));
    }

    for (const edge of att.edges) {
      if (edge.isSelf) {
        for (const p of edge.paths) p.el.setAttribute("transform", `translate(${dx}, ${dy})`);
        for (const l of edge.labels) l.el.setAttribute("transform", `translate(${dx}, ${dy})`);
        continue;
      }
      const fromBox = edge.fromId === drag.nodeId ? movingBox : edge.otherBox;
      const toBox = edge.toId === drag.nodeId ? movingBox : edge.otherBox;
      const { d, midX, midY } = buildLiveOrthogonalPath(fromBox, toBox);
      for (const p of edge.paths) p.el.setAttribute("d", d);
      for (const l of edge.labels) {
        const ldx = midX - l.origCx;
        const ldy = midY - l.origCy;
        l.el.setAttribute("transform", `translate(${ldx.toFixed(1)}, ${ldy.toFixed(1)})`);
      }
    }
  }

  function restoreAttr(el, name, val) {
    if (val === null || val === undefined) el.removeAttribute(name);
    else el.setAttribute(name, val);
  }

  function restoreLiveDragAttachments(drag) {
    if (!drag) return;
    if (drag.nodeEl) drag.nodeEl.removeAttribute("transform");
    const att = drag.attachments;
    if (!att) return;

    for (const item of att.extraNodeEls) restoreAttr(item.el, "transform", item.origTransform);
    for (const item of att.seqLifelines) restoreAttr(item.el, "transform", item.origTransform);
    for (const item of att.seqActivations) restoreAttr(item.el, "transform", item.origTransform);
    for (const msg of att.seqMsgs) {
      for (const p of msg.paths) {
        p.el.setAttribute("d", p.origD);
        restoreAttr(p.el, "transform", p.origTransform);
      }
      for (const a of msg.arrows) {
        restoreAttr(a.el, "points", a.origPoints);
        restoreAttr(a.el, "transform", a.origTransform);
      }
      for (const l of msg.labels) restoreAttr(l.el, "transform", l.origTransform);
    }
    for (const br of att.branches) br.el.setAttribute("d", br.origD);
    for (const edge of att.edges) {
      for (const p of edge.paths) {
        p.el.setAttribute("d", p.origD);
        restoreAttr(p.el, "transform", p.origTransform);
      }
      for (const l of edge.labels) restoreAttr(l.el, "transform", l.origTransform);
    }
  }

  // =========================================================================
  // Hover Dependency Highlighting & Selected Edge Path Glow
  // =========================================================================

  function clearHoverFocus() {
    hoveredNodeId = null;
    const svg = getSvg();
    if (!svg) return;
    for (const el of queryAll(svg, ".darch-dimmed")) removeClass(el, "darch-dimmed");
    for (const el of queryAll(svg, ".darch-edge-related")) removeClass(el, "darch-edge-related");
  }

  function applyHoverFocus(nodeId) {
    if (hoveredNodeId === nodeId) return;
    clearHoverFocus();
    if (!nodeId || active) return;
    const svg = getSvg();
    if (!svg) return;

    const connectedNodes = new Set([nodeId]);
    const relatedEdges = new Set();

    for (const el of queryAll(svg, "[data-from], [data-to]")) {
      const f = el.getAttribute("data-from");
      const t = el.getAttribute("data-to");
      if (f === nodeId || t === nodeId) {
        if (f) connectedNodes.add(f);
        if (t) connectedNodes.add(t);
        const key = el.getAttribute("data-edge") || el.getAttribute("data-edge-pulse") || el.getAttribute("data-edge-label");
        if (key) relatedEdges.add(key);
      }
    }
    for (const el of queryAll(svg, "[data-branch-from], [data-branch-to]")) {
      const f = el.getAttribute("data-branch-from");
      const t = el.getAttribute("data-branch-to");
      if (f === nodeId || t === nodeId) {
        if (f) connectedNodes.add(f);
        if (t) connectedNodes.add(t);
      }
    }

    // Only dim peers when this node actually connects to at least one neighbor or edge.
    if (connectedNodes.size <= 1 && relatedEdges.size === 0) return;
    hoveredNodeId = nodeId;

    for (const el of queryAll(svg, "[data-node]")) {
      const raw = el.getAttribute("data-node") || "";
      const clean = raw.endsWith("_footer") ? raw.slice(0, -7) : raw;
      if (!connectedNodes.has(clean)) addClass(el, "darch-dimmed");
    }
    for (const el of queryAll(svg, ".darch-edge, .darch-pulse, [data-edge-halo], [data-edge-label], [data-seq-arrow]")) {
      const f = el.getAttribute("data-from");
      const t = el.getAttribute("data-to");
      if (f === nodeId || t === nodeId) {
        addClass(el, "darch-edge-related");
      } else {
        addClass(el, "darch-dimmed");
      }
    }
    for (const el of queryAll(svg, "[data-branch-from], [data-branch-to]")) {
      const f = el.getAttribute("data-branch-from");
      const t = el.getAttribute("data-branch-to");
      if (f !== nodeId && t !== nodeId) addClass(el, "darch-dimmed");
    }
  }

  function applySelectionHighlight() {
    const svg = getSvg();
    if (!svg) return;
    for (const el of queryAll(svg, ".darch-edge-selected")) removeClass(el, "darch-edge-selected");
    for (const el of queryAll(svg, ".darch-label-selected")) removeClass(el, "darch-label-selected");

    if (selectedEntity.kind !== "edge" || !selectedEntity.id) return;
    for (const el of queryAll(svg, ".darch-edge")) {
      if (el.getAttribute("data-edge") === selectedEntity.id) {
        addClass(el, "darch-edge-selected");
      }
    }
    for (const el of queryAll(svg, "[data-edge-label]")) {
      if (el.getAttribute("data-edge-label") === selectedEntity.id) {
        addClass(el, "darch-label-selected");
      }
    }
  }

  function findHitEntity(target) {
    if (!target || typeof target.closest !== "function") return null;
    const nodeEl = target.closest("[data-node]");
    if (nodeEl && transformEl.contains(nodeEl)) {
      const rawId = nodeEl.getAttribute("data-node") || "";
      const cleanId = rawId.endsWith("_footer") ? rawId.slice(0, -7) : rawId;
      return { id: cleanId, kind: "node", element: nodeEl };
    }
    const edgeEl = target.closest("[data-edge]");
    if (edgeEl && transformEl.contains(edgeEl)) {
      return { id: edgeEl.getAttribute("data-edge") || "", kind: "edge", element: edgeEl };
    }
    const groupEl = target.closest("[data-group]");
    if (groupEl && transformEl.contains(groupEl)) {
      return { id: groupEl.getAttribute("data-group") || "", kind: "group", element: groupEl };
    }
    const layerEl = target.closest("[data-layer]");
    if (layerEl && transformEl.contains(layerEl)) {
      return { id: layerEl.getAttribute("data-layer") || "", kind: "layer", element: layerEl };
    }
    return null;
  }

  function isEditableTarget(target) {
    if (!target) return false;
    const tag = String(target.tagName || target.tag || "").toUpperCase();
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
    if (target.isContentEditable) return true;
    if (typeof target.closest === "function" && target.closest("input, textarea, select, [contenteditable]")) {
      return true;
    }
    return false;
  }

  function reportStageSize(force) {
    if (stopped || typeof stage.getBoundingClientRect !== "function") return;
    const rect = stage.getBoundingClientRect();
    const width = Math.round(Number(rect.width) || 0);
    const height = Math.round(Number(rect.height) || 0);
    if (width < 32 || height < 32) return;
    if (!force && Math.abs(width - lastStageW) < 2 && Math.abs(height - lastStageH) < 2) {
      return;
    }
    lastStageW = width;
    lastStageH = height;
    dioxus.send({ type: "stage_resized", width, height });
  }

  function getHighlightRing() {
    return transformEl.querySelector("[data-studio-highlight]");
  }

  function scheduleFrame() {
    if (rafId !== null) return;
    rafId = requestAnimationFrame(() => {
      rafId = null;
      if (stopped) return;
      if (active && active.mode === "drag" && active.nodeEl) {
        applyLiveDragFrame(active);
        const ring = getHighlightRing();
        if (ring && active.matchesHighlight) {
          ring.style.transform = `translate(${active.snappedDx}px, ${active.snappedDy}px)`;
        }
        renderGuides(active.guides);
      } else {
        applyTransform();
      }
    });
  }

  function onPointerDown(event) {
    if (event.button !== 0 && event.button !== 1) return;
    if (event.target && typeof event.target.closest === "function" && event.target.closest("[data-studio-no-pan]")) {
      return;
    }

    clearHoverFocus();
    const hit = findHitEntity(event.target);
    const shouldDragNode = event.button === 0 && !spaceHeld && hit && hit.kind === "node";

    event.preventDefault();
    if (typeof stage.setPointerCapture === "function") {
      try {
        stage.setPointerCapture(event.pointerId);
      } catch {}
    }

    if (shouldDragNode) {
      const svg = getSvg();
      const diagramKind = getDiagramKind(svg);
      const targetBox = peers.find((p) => p.id === hit.id) || null;
      const ring = getHighlightRing();
      const matchesHighlight = Boolean(
        ring && (!ring.getAttribute("data-studio-highlight-id") || ring.getAttribute("data-studio-highlight-id") === hit.id)
      );
      active = {
        mode: "drag",
        pointerId: event.pointerId,
        startX: event.clientX,
        startY: event.clientY,
        moved: false,
        nodeId: hit.id,
        nodeEl: hit.element,
        diagramKind,
        lockY: diagramKind === "sequence",
        targetBox,
        matchesHighlight,
        attachments: collectLiveDragAttachments(svg, hit.id, diagramKind),
        snappedDx: 0,
        snappedDy: 0,
        guides: [],
      };
    } else {
      active = {
        mode: "pan",
        pointerId: event.pointerId,
        startX: event.clientX,
        startY: event.clientY,
        startPanX: camera.pan_x,
        startPanY: camera.pan_y,
        moved: false,
        hit,
      };
    }
  }

  // Strictly zero dioxus.send() calls inside pointermove!
  function onPointerMove(event) {
    if (!active) {
      const hit = findHitEntity(event.target);
      if (hit && hit.kind === "node") {
        applyHoverFocus(hit.id);
      } else if (hoveredNodeId !== null) {
        clearHoverFocus();
      }
      return;
    }
    if (event.pointerId !== active.pointerId) return;
    const screenDx = event.clientX - active.startX;
    const screenDy = event.clientY - active.startY;
    if (!active.moved && Math.hypot(screenDx, screenDy) >= CLICK_THRESHOLD_PX) {
      active.moved = true;
    }
    if (!active.moved) return;

    if (active.mode === "pan") {
      camera.pan_x = active.startPanX + screenDx;
      camera.pan_y = active.startPanY + screenDy;
    } else if (active.mode === "drag") {
      const svgDx = screenDx / camera.zoom;
      const svgDy = screenDy / camera.zoom;
      const snapped = computeSnappedDrag(
        active.targetBox,
        active.nodeId,
        svgDx,
        svgDy,
        active.lockY,
        Boolean(event.shiftKey),
        Boolean(event.altKey)
      );
      active.snappedDx = snapped.dx;
      active.snappedDy = snapped.dy;
      active.guides = snapped.guides;
    }
    scheduleFrame();
  }

  function finishPointer(event, cancelled) {
    if (!active) return;
    if (event && event.pointerId !== undefined && event.pointerId !== active.pointerId) return;
    const state = active;
    active = null;

    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    if (typeof stage.releasePointerCapture === "function" && state.pointerId !== undefined) {
      try {
        if (typeof stage.hasPointerCapture !== "function" || stage.hasPointerCapture(state.pointerId)) {
          stage.releasePointerCapture(state.pointerId);
        }
      } catch {}
    }

    clearGuides();

    if (state.mode === "drag") {
      const ring = getHighlightRing();
      if (ring) ring.style.transform = "";
      if (cancelled || !state.moved) {
        restoreLiveDragAttachments(state);
        if (!cancelled) {
          dioxus.send({
            type: "select_entity",
            entity_id: state.nodeId,
            entity_kind: "node",
          });
        }
        return;
      }
      if (state.snappedDx !== 0 || state.snappedDy !== 0) {
        // Keep live rubber-banded geometry on screen until Rust's A* SVG replaces it (zero snap-back flicker).
        dioxus.send({
          type: "node_drag_commit",
          node_id: state.nodeId,
          dx: state.snappedDx,
          dy: state.snappedDy,
        });
      } else {
        restoreLiveDragAttachments(state);
        dioxus.send({
          type: "select_entity",
          entity_id: state.nodeId,
          entity_kind: "node",
        });
      }
      return;
    }

    if (state.mode === "pan") {
      applyTransform();
      if (!cancelled && !state.moved) {
        dioxus.send({
          type: "select_entity",
          entity_id: state.hit ? state.hit.id : null,
          entity_kind: state.hit ? state.hit.kind : null,
        });
      } else if (!cancelled && state.moved) {
        dioxus.send({
          type: "viewport_commit",
          zoom: camera.zoom,
          pan_x: camera.pan_x,
          pan_y: camera.pan_y,
        });
      }
    }
  }

  // Strictly zero synchronous dioxus.send() calls inside wheel!
  function onWheel(event) {
    event.preventDefault();
    const rect = stage.getBoundingClientRect();
    const cursorX = event.clientX - rect.left;
    const cursorY = event.clientY - rect.top;
    const factor = Math.exp(-event.deltaY * 0.0018);
    const svgX = (cursorX - camera.pan_x) / camera.zoom;
    const svgY = (cursorY - camera.pan_y) / camera.zoom;
    const nextZoom = clamp(camera.zoom * factor, MIN_ZOOM, MAX_ZOOM);
    camera.zoom = nextZoom;
    camera.pan_x = cursorX - svgX * nextZoom;
    camera.pan_y = cursorY - svgY * nextZoom;
    scheduleFrame();

    if (wheelTimer !== null) clearTimeout(wheelTimer);
    wheelTimer = setTimeout(() => {
      wheelTimer = null;
      if (stopped) return;
      dioxus.send({
        type: "viewport_commit",
        zoom: camera.zoom,
        pan_x: camera.pan_x,
        pan_y: camera.pan_y,
      });
    }, WHEEL_COMMIT_MS);
  }

  function onContextMenu(event) {
    event.preventDefault();
    clearHoverFocus();
    const hit = findHitEntity(event.target);
    dioxus.send({
      type: "context_menu_request",
      client_x: event.clientX,
      client_y: event.clientY,
      entity_id: hit ? hit.id : null,
      entity_kind: hit ? hit.kind : null,
    });
  }

  function onDoubleClick(event) {
    if (event.target && typeof event.target.closest === "function" && event.target.closest("[data-studio-no-pan]")) {
      return;
    }
    const hit = findHitEntity(event.target);
    if (!hit) {
      dioxus.send({ type: "fit_request" });
    }
  }

  function onKeyDown(event) {
    if (event.code === "Escape" && active && active.mode === "drag") {
      event.preventDefault();
      finishPointer({ pointerId: active.pointerId }, true);
      return;
    }
    if (event.code === "Space" && !isEditableTarget(event.target)) {
      spaceHeld = true;
    }
  }

  function onKeyUp(event) {
    if (event.code === "Space") spaceHeld = false;
  }

  function onWindowBlur() {
    spaceHeld = false;
    clearHoverFocus();
    if (active) finishPointer({ pointerId: active.pointerId }, true);
  }

  function onPointerLeave() {
    if (!active) clearHoverFocus();
  }

  const onPointerUp = (e) => finishPointer(e, false);
  const onPointerCancel = (e) => finishPointer(e, true);
  const onLostPointerCapture = (e) => {
    if (active && e.pointerId === active.pointerId) {
      finishPointer(e, true);
    }
  };

  applyTransform();
  reportStageSize(true);
  stage.addEventListener("pointerdown", onPointerDown);
  stage.addEventListener("pointermove", onPointerMove);
  stage.addEventListener("pointerup", onPointerUp);
  stage.addEventListener("pointercancel", onPointerCancel);
  stage.addEventListener("lostpointercapture", onLostPointerCapture);
  stage.addEventListener("pointerleave", onPointerLeave);
  stage.addEventListener("wheel", onWheel, { passive: false });
  stage.addEventListener("contextmenu", onContextMenu);
  stage.addEventListener("dblclick", onDoubleClick);
  window.addEventListener("keydown", onKeyDown);
  window.addEventListener("keyup", onKeyUp);
  window.addEventListener("blur", onWindowBlur);

  let resizeObserver = null;
  if (typeof ResizeObserver === "function") {
    resizeObserver = new ResizeObserver(() => {
      if (resizeTimer !== null) clearTimeout(resizeTimer);
      resizeTimer = setTimeout(() => {
        resizeTimer = null;
        reportStageSize(false);
      }, RESIZE_DEBOUNCE_MS);
    });
    resizeObserver.observe(stage);
  }

  // Listen for imperative Rust commands (SetCamera / UpdatePeers / SetSelection) without blocking unmount.
  (async () => {
    while (!stopped) {
      let cmd;
      try {
        cmd = await dioxus.recv();
      } catch {
        break;
      }
      if (!cmd || stopped) break;
      if (cmd.type === "set_camera" && cmd.camera) {
        camera = {
          zoom: clamp(Number(cmd.camera.zoom) || 1.0, MIN_ZOOM, MAX_ZOOM),
          pan_x: Number(cmd.camera.pan_x) || 0.0,
          pan_y: Number(cmd.camera.pan_y) || 0.0,
        };
        applyTransform();
      } else if (cmd.type === "update_peers" && Array.isArray(cmd.peers)) {
        peers = cmd.peers;
        requestAnimationFrame(() => {
          if (!stopped) applySelectionHighlight();
        });
      } else if (cmd.type === "set_selection") {
        selectedEntity = {
          id: cmd.entity_id || null,
          kind: cmd.entity_kind || null,
        };
        applySelectionHighlight();
      }
    }
  })();

  let observer = null;
  let resolveLifecycle = null;
  function cleanup() {
    if (stopped) return;
    stopped = true;
    if (stage.__darchViewportCleanup === cleanup) {
      delete stage.__darchViewportCleanup;
    }
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    if (wheelTimer !== null) {
      clearTimeout(wheelTimer);
      wheelTimer = null;
    }
    if (resizeTimer !== null) {
      clearTimeout(resizeTimer);
      resizeTimer = null;
    }
    if (resizeObserver) {
      resizeObserver.disconnect();
      resizeObserver = null;
    }
    if (observer) {
      observer.disconnect();
      observer = null;
    }
    stage.removeEventListener("pointerdown", onPointerDown);
    stage.removeEventListener("pointermove", onPointerMove);
    stage.removeEventListener("pointerup", onPointerUp);
    stage.removeEventListener("pointercancel", onPointerCancel);
    stage.removeEventListener("lostpointercapture", onLostPointerCapture);
    stage.removeEventListener("pointerleave", onPointerLeave);
    stage.removeEventListener("wheel", onWheel);
    stage.removeEventListener("contextmenu", onContextMenu);
    stage.removeEventListener("dblclick", onDoubleClick);
    window.removeEventListener("keydown", onKeyDown);
    window.removeEventListener("keyup", onKeyUp);
    window.removeEventListener("blur", onWindowBlur);
    if (resolveLifecycle) {
      const r = resolveLifecycle;
      resolveLifecycle = null;
      r();
    }
  }
  stage.__darchViewportCleanup = cleanup;

  await new Promise((resolve) => {
    resolveLifecycle = resolve;
    observer = new MutationObserver((records) => {
      if (records.some((r) => r.removedNodes.length > 0) && !stage.isConnected) {
        cleanup();
      }
    });
    observer.observe(document.documentElement, { subtree: true, childList: true });
  });

  cleanup();
}
