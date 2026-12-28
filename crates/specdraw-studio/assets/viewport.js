export async function run(dioxus) {
  const init = await dioxus.recv();
  if (!init || init.type !== "init") return;

  const stage = document.querySelector(`[data-studio-stage="${init.stage_id}"]`);
  if (!stage) return;
  const transformEl = stage.querySelector("[data-studio-transform]");
  if (!transformEl) return;

  // Defensive singleton guard: if re-initialized on the same stage, tear down any prior instance immediately.
  if (typeof stage.__specdrawViewportCleanup === "function") {
    stage.__specdrawViewportCleanup();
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
  let multiSelectedIds = new Set();
  let marqueeEl = null;

  let active = null; // { mode: "pan" | "drag" | "multi_drag" | "marquee" | "waypoint" | "port_connect" | "endpoint_reconnect" | "minimap", ... }
  let connectMode = null; // { fromId, fromSide, curPt, targetNodeId, targetSide }
  let hoveredNodeId = null;
  let portHoverNodeId = null;
  let rafId = null;
  let wheelTimer = null;
  let wheelGestureMode = null;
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

  function syncMinimapViewport() {
    const mmSvg = stage.querySelector("[data-studio-minimap-svg]");
    if (!mmSvg) return;
    const vpRect = mmSvg.querySelector("[data-minimap-viewport]");
    if (!vpRect) return;
    const stageRect = typeof stage.getBoundingClientRect === "function" ? stage.getBoundingClientRect() : null;
    const stageW = stageRect && stageRect.width > 0 ? stageRect.width : lastStageW || 840;
    const stageH = stageRect && stageRect.height > 0 ? stageRect.height : lastStageH || 680;
    const vx = -camera.pan_x / camera.zoom;
    const vy = -camera.pan_y / camera.zoom;
    const vw = Math.max(8, stageW / camera.zoom);
    const vh = Math.max(8, stageH / camera.zoom);
    vpRect.setAttribute("x", vx.toFixed(1));
    vpRect.setAttribute("y", vy.toFixed(1));
    vpRect.setAttribute("width", vw.toFixed(1));
    vpRect.setAttribute("height", vh.toFixed(1));
  }

  function applyMinimapPointer(mmSvg, clientX, clientY) {
    const cw = Math.max(1, Number(mmSvg.getAttribute("data-canvas-w")) || 1);
    const ch = Math.max(1, Number(mmSvg.getAttribute("data-canvas-h")) || 1);
    const mmRect = typeof mmSvg.getBoundingClientRect === "function" ? mmSvg.getBoundingClientRect() : null;
    if (!mmRect || mmRect.width <= 0 || mmRect.height <= 0) return;
    const scale = Math.min(mmRect.width / cw, mmRect.height / ch);
    const drawW = cw * scale;
    const drawH = ch * scale;
    const offsetX = mmRect.left + (mmRect.width - drawW) * 0.5;
    const offsetY = mmRect.top + (mmRect.height - drawH) * 0.5;
    const targetSvgX = clamp((clientX - offsetX) / scale, 0, cw);
    const targetSvgY = clamp((clientY - offsetY) / scale, 0, ch);
    const stageRect = typeof stage.getBoundingClientRect === "function" ? stage.getBoundingClientRect() : null;
    const stageW = stageRect && stageRect.width > 0 ? stageRect.width : lastStageW || 840;
    const stageH = stageRect && stageRect.height > 0 ? stageRect.height : lastStageH || 680;
    camera.pan_x = stageW * 0.5 - targetSvgX * camera.zoom;
    camera.pan_y = stageH * 0.5 - targetSvgY * camera.zoom;
  }

  function applyTransform() {
    transformEl.style.transform = `matrix(${camera.zoom.toFixed(4)}, 0, 0, ${camera.zoom.toFixed(4)}, ${camera.pan_x.toFixed(2)}, ${camera.pan_y.toFixed(2)})`;
    syncMinimapViewport();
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
        const inset = msg.arrows.length > 0 ? 3.0 : 0.0;
        const origTipX = msg.origLine.x2 + origDir * inset;
        const newX1 = msg.fromId === drag.nodeId ? msg.origLine.x1 + dx : msg.origLine.x1;
        const newTipX = msg.toId === drag.nodeId ? origTipX + dx : origTipX;
        const dir = newTipX >= newX1 ? 1 : -1;
        const newLineX2 = newTipX - dir * inset;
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
    for (const el of queryAll(svg, ".specdraw-dimmed")) removeClass(el, "specdraw-dimmed");
    for (const el of queryAll(svg, ".specdraw-edge-related")) removeClass(el, "specdraw-edge-related");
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
      if (!connectedNodes.has(clean)) addClass(el, "specdraw-dimmed");
    }
    for (const el of queryAll(svg, ".specdraw-edge, .specdraw-pulse, [data-edge-halo], [data-edge-label], [data-seq-arrow]")) {
      const f = el.getAttribute("data-from");
      const t = el.getAttribute("data-to");
      if (f === nodeId || t === nodeId) {
        addClass(el, "specdraw-edge-related");
      } else {
        addClass(el, "specdraw-dimmed");
      }
    }
    for (const el of queryAll(svg, "[data-branch-from], [data-branch-to]")) {
      const f = el.getAttribute("data-branch-from");
      const t = el.getAttribute("data-branch-to");
      if (f !== nodeId && t !== nodeId) addClass(el, "specdraw-dimmed");
    }
  }

  function parsePointList(raw) {
    if (!raw) return [];
    const pts = [];
    for (const part of String(raw).split(";")) {
      const pieces = part.split(",");
      if (pieces.length !== 2) continue;
      const x = Number(pieces[0]);
      const y = Number(pieces[1]);
      if (Number.isFinite(x) && Number.isFinite(y)) pts.push({ x, y });
    }
    return pts;
  }

  function buildLiveWaypointPath(fromPt, fromSide, toPt, toSide, waypoints) {
    if (!waypoints || waypoints.length === 0) {
      return roundedOrthogonalSvgPath([fromPt, toPt]);
    }
    const raw = [fromPt];
    const first = waypoints[0];
    if (fromSide === "top" || fromSide === "bottom") {
      raw.push({ x: fromPt.x, y: first.y });
    } else {
      raw.push({ x: first.x, y: fromPt.y });
    }
    raw.push(first);

    let lastHoriz = fromSide === "top" || fromSide === "bottom";
    for (let i = 1; i < waypoints.length; i++) {
      const prev = waypoints[i - 1];
      const cur = waypoints[i];
      if (lastHoriz) {
        raw.push({ x: prev.x, y: cur.y });
      } else {
        raw.push({ x: cur.x, y: prev.y });
      }
      raw.push(cur);
      lastHoriz = !lastHoriz;
    }

    const lastWp = waypoints[waypoints.length - 1];
    if (toSide === "top" || toSide === "bottom") {
      raw.push({ x: toPt.x, y: lastWp.y });
    } else {
      raw.push({ x: lastWp.x, y: toPt.y });
    }
    raw.push(toPt);
    return roundedOrthogonalSvgPath(raw);
  }

  function pointToSegmentDist(pt, a, b) {
    const dx = b.x - a.x;
    const dy = b.y - a.y;
    const lenSq = dx * dx + dy * dy;
    if (lenSq < 1e-6) return Math.hypot(pt.x - a.x, pt.y - a.y);
    const t = clamp(((pt.x - a.x) * dx + (pt.y - a.y) * dy) / lenSq, 0, 1);
    return Math.hypot(pt.x - (a.x + t * dx), pt.y - (a.y + t * dy));
  }

  function computeInsertIndex(routedPts, userWaypoints, segIndex) {
    if (!userWaypoints.length || routedPts.length < 2) return 0;
    let insertIdx = 0;
    for (const wp of userWaypoints) {
      let bestSeg = 0;
      let bestDist = Infinity;
      for (let s = 0; s < routedPts.length - 1; s++) {
        const d = pointToSegmentDist(wp, routedPts[s], routedPts[s + 1]);
        if (d < bestDist) {
          bestDist = d;
          bestSeg = s;
        }
      }
      if (bestSeg < segIndex) insertIdx += 1;
    }
    return insertIdx;
  }

  function clearEdgeHandles() {
    const svg = getSvg();
    if (!svg) return;
    const layer = svg.querySelector("[data-studio-edge-handles]");
    if (layer && layer.parent) layer.parent.removeChild(layer);
    else if (layer && typeof layer.remove === "function") layer.remove();
  }

  function normalizeElement(target) {
    if (!target) return null;
    if (target.nodeType === 3) return target.parentElement || target.parentNode || null;
    return target;
  }

  function clientToSvg(clientX, clientY) {
    const rect =
      typeof stage.getBoundingClientRect === "function"
        ? stage.getBoundingClientRect()
        : { left: 0, top: 0 };
    return {
      x: (clientX - rect.left - camera.pan_x) / camera.zoom,
      y: (clientY - rect.top - camera.pan_y) / camera.zoom,
    };
  }

  function distanceToBox(pt, box) {
    const dx = Math.max(box.x - pt.x, 0, pt.x - (box.x + box.w));
    const dy = Math.max(box.y - pt.y, 0, pt.y - (box.y + box.h));
    return Math.hypot(dx, dy);
  }

  function closestPortSide(box, pt, diagramKind) {
    const sides = diagramKind === "sequence" ? ["left", "right"] : ["top", "right", "bottom", "left"];
    let bestSide = sides[0];
    let bestDist = Infinity;
    for (const side of sides) {
      const p = portOnSide(box, side);
      const d = Math.hypot(pt.x - p.x, pt.y - p.y);
      if (d < bestDist) {
        bestDist = d;
        bestSide = side;
      }
    }
    return bestSide;
  }

  function inferSideBetweenBoxes(fromBox, toPt, diagramKind) {
    const fcx = fromBox.x + fromBox.w * 0.5;
    const fcy = fromBox.y + fromBox.h * 0.5;
    const dx = toPt.x - fcx;
    const dy = toPt.y - fcy;
    if (diagramKind === "sequence") {
      return dx >= 0 ? "right" : "left";
    }
    if (Math.abs(dx) >= Math.abs(dy)) {
      return dx >= 0 ? "right" : "left";
    }
    return dy >= 0 ? "bottom" : "top";
  }

  function allowsSelfLoop(diagramKind) {
    return (
      diagramKind === "flowchart" ||
      diagramKind === "sequence" ||
      diagramKind === "class" ||
      diagramKind === "state"
    );
  }

  function findPeerAtPoint(pt, pad, excludeId, diagramKind) {
    let best = null;
    let bestDist = Infinity;
    for (const peer of peers) {
      if (excludeId && peer.id === excludeId) continue;
      if (
        pt.x >= peer.x - pad &&
        pt.x <= peer.x + peer.w + pad &&
        pt.y >= peer.y - pad &&
        pt.y <= peer.y + peer.h + pad
      ) {
        const d = distanceToBox(pt, peer);
        if (d < bestDist) {
          bestDist = d;
          best = peer;
        }
      }
    }
    if (!best) return null;
    return {
      peer: best,
      side: closestPortSide(best, pt, diagramKind),
    };
  }

  function minDistanceToAnyPeer(pt) {
    let minD = Infinity;
    for (const peer of peers) {
      const d = distanceToBox(pt, peer);
      if (d < minD) minD = d;
    }
    return minD;
  }

  function buildLiveConnectPath(startPt, fromSide, endPt, toSide) {
    const pts = [startPt];
    const stub = 18;
    const s1 =
      fromSide === "top"
        ? { x: startPt.x, y: startPt.y - stub }
        : fromSide === "bottom"
          ? { x: startPt.x, y: startPt.y + stub }
          : fromSide === "left"
            ? { x: startPt.x - stub, y: startPt.y }
            : fromSide === "right"
              ? { x: startPt.x + stub, y: startPt.y }
              : null;
    if (s1) pts.push(s1);
    const a = s1 || startPt;
    if (toSide === "top" || toSide === "bottom") {
      const midY = (a.y + endPt.y) * 0.5;
      pts.push({ x: a.x, y: midY }, { x: endPt.x, y: midY });
    } else if (toSide === "left" || toSide === "right") {
      const midX = (a.x + endPt.x) * 0.5;
      pts.push({ x: midX, y: a.y }, { x: midX, y: endPt.y });
    } else if (fromSide === "top" || fromSide === "bottom") {
      pts.push({ x: a.x, y: endPt.y });
    } else {
      pts.push({ x: endPt.x, y: a.y });
    }
    pts.push(endPt);
    return roundedOrthogonalSvgPath(pts).d;
  }

  function clearNodePorts() {
    const svg = getSvg();
    if (!svg) return;
    const layer = svg.querySelector("[data-studio-node-ports]");
    if (layer && layer.parent) layer.parent.removeChild(layer);
    else if (layer && typeof layer.remove === "function") layer.remove();
  }

  function syncNodePorts() {
    clearNodePorts();
    if (active || connectMode) return;
    const targetNodeId =
      portHoverNodeId ||
      (selectedEntity.kind === "node" && multiSelectedIds.size <= 1 ? selectedEntity.id : null);
    if (!targetNodeId) return;
    const svg = getSvg();
    if (!svg) return;
    const box = peers.find((p) => p.id === targetNodeId);
    if (!box) return;
    const diagramKind = getDiagramKind(svg);
    const sides = diagramKind === "sequence" ? ["left", "right"] : ["top", "right", "bottom", "left"];

    const layer = document.createElementNS("http://www.w3.org/2000/svg", "g");
    layer.setAttribute("data-studio-node-ports", "true");
    layer.setAttribute("data-port-node", targetNodeId);
    for (const side of sides) {
      const pt = portOnSide(box, side);
      const circle = document.createElementNS("http://www.w3.org/2000/svg", "circle");
      circle.setAttribute("class", "specdraw-node-port");
      circle.setAttribute("data-node-port", side);
      circle.setAttribute("data-port-node", targetNodeId);
      circle.setAttribute("cx", pt.x.toFixed(1));
      circle.setAttribute("cy", pt.y.toFixed(1));
      circle.setAttribute("r", "5.5");
      layer.appendChild(circle);
    }
    svg.appendChild(layer);
  }

  function ensureConnectPreviewLayer() {
    const svg = getSvg();
    if (!svg) return null;
    let layer = svg.querySelector("[data-studio-connect-preview]");
    if (!layer) {
      layer = document.createElementNS("http://www.w3.org/2000/svg", "g");
      layer.setAttribute("data-studio-connect-preview", "true");
      layer.setAttribute("pointer-events", "none");
      svg.appendChild(layer);
    }
    return layer;
  }

  function clearConnectPreview() {
    const svg = getSvg();
    const layer = svg ? svg.querySelector("[data-studio-connect-preview]") : null;
    if (layer) {
      while (layer.firstChild) layer.removeChild(layer.firstChild);
    }
  }

  function renderConnectPreview(opts) {
    const layer = ensureConnectPreviewLayer();
    if (!layer) return;
    while (layer.firstChild) layer.removeChild(layer.firstChild);
    const wire = document.createElementNS("http://www.w3.org/2000/svg", "path");
    wire.setAttribute(
      "class",
      opts.isDisconnect ? "specdraw-connect-wire is-disconnect" : "specdraw-connect-wire"
    );
    wire.setAttribute(
      "d",
      buildLiveConnectPath(opts.startPt, opts.fromSide, opts.endPt, opts.toSide)
    );
    layer.appendChild(wire);

    if (opts.targetBox) {
      const snapRect = document.createElementNS("http://www.w3.org/2000/svg", "rect");
      snapRect.setAttribute("class", "specdraw-connect-snap");
      snapRect.setAttribute("x", (opts.targetBox.x - 4).toFixed(1));
      snapRect.setAttribute("y", (opts.targetBox.y - 4).toFixed(1));
      snapRect.setAttribute("width", (opts.targetBox.w + 8).toFixed(1));
      snapRect.setAttribute("height", (opts.targetBox.h + 8).toFixed(1));
      snapRect.setAttribute("rx", "8");
      layer.appendChild(snapRect);

      const dot = document.createElementNS("http://www.w3.org/2000/svg", "circle");
      dot.setAttribute("class", "specdraw-connect-snap-dot");
      dot.setAttribute("cx", opts.endPt.x.toFixed(1));
      dot.setAttribute("cy", opts.endPt.y.toFixed(1));
      dot.setAttribute("r", "5");
      layer.appendChild(dot);
    } else if (opts.isDisconnect) {
      const ring = document.createElementNS("http://www.w3.org/2000/svg", "circle");
      ring.setAttribute("class", "specdraw-connect-disconnect-ring");
      ring.setAttribute("cx", opts.endPt.x.toFixed(1));
      ring.setAttribute("cy", opts.endPt.y.toFixed(1));
      ring.setAttribute("r", "9");
      layer.appendChild(ring);
    } else if (opts.showNewNodeHint) {
      const ghost = document.createElementNS("http://www.w3.org/2000/svg", "rect");
      ghost.setAttribute("class", "specdraw-connect-new-hint");
      ghost.setAttribute("x", (opts.endPt.x - 60).toFixed(1));
      ghost.setAttribute("y", (opts.endPt.y - 22).toFixed(1));
      ghost.setAttribute("width", "120");
      ghost.setAttribute("height", "44");
      ghost.setAttribute("rx", "8");
      layer.appendChild(ghost);
    }
  }

  function startConnectMode(fromId, fromSide) {
    const box = peers.find((p) => p.id === fromId);
    if (!box) return;
    clearHoverFocus();
    portHoverNodeId = null;
    connectMode = {
      fromId,
      fromSide: fromSide || null,
      curPt: null,
      targetNodeId: null,
      targetSide: null,
    };
    stage.setAttribute("data-studio-connect-mode", "true");
    clearNodePorts();
    clearConnectPreview();
  }

  function cancelConnectMode() {
    if (!connectMode) return;
    connectMode = null;
    stage.removeAttribute("data-studio-connect-mode");
    clearConnectPreview();
    syncNodePorts();
  }

  function renderEdgeWaypointHandles() {
    clearEdgeHandles();
    if (selectedEntity.kind !== "edge" || !selectedEntity.id) return;
    const svg = getSvg();
    if (!svg) return;
    const edgeEl = queryAll(svg, ".specdraw-edge").find(
      (el) => el.getAttribute("data-edge") === selectedEntity.id
    );
    if (!edgeEl) return;
    let routedPts = parsePointList(edgeEl.getAttribute("data-edge-points"));
    let isSeqEdge = false;
    if (routedPts.length < 2) {
      const line = parseHorizontalLineD(edgeEl.getAttribute("d") || "");
      if (line) {
        routedPts = [
          { x: line.x1, y: line.y },
          { x: line.x2, y: line.y },
        ];
        isSeqEdge = true;
      } else {
        return;
      }
    }
    const userWaypoints = isSeqEdge ? [] : parsePointList(edgeEl.getAttribute("data-edge-waypoints"));
    const fromId = edgeEl.getAttribute("data-from") || "";
    const toId = edgeEl.getAttribute("data-to") || "";

    const layer = document.createElementNS("http://www.w3.org/2000/svg", "g");
    layer.setAttribute("data-studio-edge-handles", "true");
    layer.setAttribute("data-edge-key", selectedEntity.id);

    if (!isSeqEdge) {
      // Midpoint insert handles on every straight segment long enough to bend cleanly.
      for (let i = 0; i < routedPts.length - 1; i++) {
        const a = routedPts[i];
        const b = routedPts[i + 1];
        if (Math.hypot(b.x - a.x, b.y - a.y) < 28) continue;
        const mx = (a.x + b.x) * 0.5;
        const my = (a.y + b.y) * 0.5;
        if (userWaypoints.some((wp) => Math.hypot(wp.x - mx, wp.y - my) < 14)) continue;
        const insertIdx = computeInsertIndex(routedPts, userWaypoints, i);
        const circle = document.createElementNS("http://www.w3.org/2000/svg", "circle");
        circle.setAttribute("class", "specdraw-wp-insert");
        circle.setAttribute("data-edge-handle", "insert");
        circle.setAttribute("data-edge-key", selectedEntity.id);
        circle.setAttribute("data-insert-idx", String(insertIdx));
        circle.setAttribute("cx", mx.toFixed(1));
        circle.setAttribute("cy", my.toFixed(1));
        circle.setAttribute("r", "5.5");
        layer.appendChild(circle);
      }

      // Solid draggable handles for each explicit user waypoint (double-click to remove).
      for (let i = 0; i < userWaypoints.length; i++) {
        const wp = userWaypoints[i];
        const circle = document.createElementNS("http://www.w3.org/2000/svg", "circle");
        circle.setAttribute("class", "specdraw-wp-handle");
        circle.setAttribute("data-edge-handle", "waypoint");
        circle.setAttribute("data-edge-key", selectedEntity.id);
        circle.setAttribute("data-wp-idx", String(i));
        circle.setAttribute("cx", wp.x.toFixed(1));
        circle.setAttribute("cy", wp.y.toFixed(1));
        circle.setAttribute("r", "6");
        layer.appendChild(circle);
      }
    }

    // Draggable start & end reconnect/disconnect endpoint handles.
    if (fromId && toId) {
      const startPt = routedPts[0];
      const endPt = routedPts[routedPts.length - 1];
      for (const [endName, pt] of [
        ["from", startPt],
        ["to", endPt],
      ]) {
        const ep = document.createElementNS("http://www.w3.org/2000/svg", "circle");
        ep.setAttribute("class", "specdraw-edge-endpoint");
        ep.setAttribute("data-edge-handle", "endpoint");
        ep.setAttribute("data-edge-end", endName);
        ep.setAttribute("data-edge-key", selectedEntity.id);
        ep.setAttribute("cx", pt.x.toFixed(1));
        ep.setAttribute("cy", pt.y.toFixed(1));
        ep.setAttribute("r", "6");
        layer.appendChild(ep);
      }
    }

    svg.appendChild(layer);
  }

  function collectEdgeWaypointTarget(svg, edgeKey) {
    const edgeEl = queryAll(svg, ".specdraw-edge").find((el) => el.getAttribute("data-edge") === edgeKey);
    if (!edgeEl) return null;
    const routedPts = parsePointList(edgeEl.getAttribute("data-edge-points"));
    if (routedPts.length < 2) return null;
    const origWaypoints = parsePointList(edgeEl.getAttribute("data-edge-waypoints"));
    const paths = [];
    for (const el of queryAll(svg, ".specdraw-edge, .specdraw-pulse, [data-edge-halo], .specdraw-edge-hit")) {
      const key =
        el.getAttribute("data-edge") ||
        el.getAttribute("data-edge-pulse") ||
        el.getAttribute("data-edge-halo");
      if (key === edgeKey) {
        paths.push({ el, origD: el.getAttribute("d") || "" });
      }
    }
    const labels = [];
    for (const el of queryAll(svg, "[data-edge-label]")) {
      if (el.getAttribute("data-edge-label") === edgeKey) {
        labels.push({
          el,
          origCx: Number(el.getAttribute("data-label-cx")) || 0,
          origCy: Number(el.getAttribute("data-label-cy")) || 0,
          origTransform: el.getAttribute("transform"),
        });
      }
    }
    return {
      fromPt: routedPts[0],
      toPt: routedPts[routedPts.length - 1],
      fromSide: edgeEl.getAttribute("data-from-side") || "bottom",
      toSide: edgeEl.getAttribute("data-to-side") || "top",
      origWaypoints,
      paths,
      labels,
    };
  }

  function applySelectionHighlight() {
    const svg = getSvg();
    if (!svg) return;
    for (const el of queryAll(svg, ".specdraw-edge-selected")) removeClass(el, "specdraw-edge-selected");
    for (const el of queryAll(svg, ".specdraw-label-selected")) removeClass(el, "specdraw-label-selected");

    if (selectedEntity.kind !== "edge" || !selectedEntity.id) {
      clearEdgeHandles();
      syncNodePorts();
      return;
    }
    for (const el of queryAll(svg, ".specdraw-edge")) {
      if (el.getAttribute("data-edge") === selectedEntity.id) {
        addClass(el, "specdraw-edge-selected");
      }
    }
    for (const el of queryAll(svg, "[data-edge-label]")) {
      if (el.getAttribute("data-edge-label") === selectedEntity.id) {
        addClass(el, "specdraw-label-selected");
      }
    }
    renderEdgeWaypointHandles();
    syncNodePorts();
  }

  function findHitEntity(target) {
    const el = normalizeElement(target);
    if (!el || typeof el.closest !== "function") return null;
    const nodeEl = el.closest("[data-node]");
    if (nodeEl && transformEl.contains(nodeEl)) {
      const rawId = nodeEl.getAttribute("data-node") || "";
      const cleanId = rawId.endsWith("_footer") ? rawId.slice(0, -7) : rawId;
      return { id: cleanId, kind: "node", element: nodeEl };
    }
    const edgeEl = el.closest("[data-edge]");
    if (edgeEl && transformEl.contains(edgeEl)) {
      return { id: edgeEl.getAttribute("data-edge") || "", kind: "edge", element: edgeEl };
    }
    const groupEl = el.closest("[data-group]");
    if (groupEl && transformEl.contains(groupEl)) {
      return { id: groupEl.getAttribute("data-group") || "", kind: "group", element: groupEl };
    }
    const layerEl = el.closest("[data-layer]");
    if (layerEl && transformEl.contains(layerEl)) {
      return { id: layerEl.getAttribute("data-layer") || "", kind: "layer", element: layerEl };
    }
    return null;
  }

  function isEditableTarget(target) {
    const el = normalizeElement(target);
    if (!el) return false;
    const tag = String(el.tagName || el.tag || "").toUpperCase();
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
    if (el.isContentEditable) return true;
    if (typeof el.closest === "function" && el.closest("input, textarea, select, [contenteditable]")) {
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
    syncMinimapViewport();
    dioxus.send({ type: "stage_resized", width, height });
  }

  function getHighlightRing() {
    return transformEl.querySelector("[data-studio-highlight]");
  }

  function clearMarquee() {
    if (marqueeEl && marqueeEl.parentNode) {
      marqueeEl.parentNode.removeChild(marqueeEl);
    }
    marqueeEl = null;
  }

  function renderMarquee(x0, y0, x1, y1) {
    const left = Math.min(x0, x1);
    const top = Math.min(y0, y1);
    const width = Math.abs(x1 - x0);
    const height = Math.abs(y1 - y0);
    if (!marqueeEl && typeof document !== "undefined" && typeof document.createElement === "function") {
      marqueeEl = document.createElement("div");
      marqueeEl.setAttribute("class", "studio-marquee-box");
      marqueeEl.setAttribute("data-studio-marquee", "true");
      stage.appendChild(marqueeEl);
    }
    if (!marqueeEl || !marqueeEl.style) return;
    marqueeEl.style.left = `${left.toFixed(1)}px`;
    marqueeEl.style.top = `${top.toFixed(1)}px`;
    marqueeEl.style.width = `${width.toFixed(1)}px`;
    marqueeEl.style.height = `${height.toFixed(1)}px`;
  }

  function computeSnappedMultiDrag(groupBox, movingSet, rawDx, rawDy, lockY, shiftHeld, altHeld) {
    const effDy = lockY ? 0 : rawDy;
    const step = shiftHeld ? SHIFT_GRID_STEP : gridStep;
    if (!groupBox || altHeld) {
      return { dx: snapGrid(rawDx, step), dy: lockY ? 0 : snapGrid(effDy, step), guides: [] };
    }
    const candX = groupBox.x + rawDx;
    const candY = groupBox.y + effDy;
    const targetXs = [candX, candX + groupBox.w * 0.5, candX + groupBox.w];
    const targetYs = [candY, candY + groupBox.h * 0.5, candY + groupBox.h];
    let bestX = null;
    let bestY = null;
    for (const peer of peers) {
      if (movingSet.has(peer.id)) continue;
      const peerXs = [peer.x, peer.x + peer.w * 0.5, peer.x + peer.w];
      for (let i = 0; i < 3; i += 1) {
        const diff = peerXs[i] - targetXs[i];
        const err = Math.abs(diff);
        if (err <= snapTol && (!bestX || err < bestX.err)) {
          bestX = { err, diff, pos: peerXs[i] };
        }
      }
      if (!lockY) {
        const peerYs = [peer.y, peer.y + peer.h * 0.5, peer.y + peer.h];
        for (let i = 0; i < 3; i += 1) {
          const diff = peerYs[i] - targetYs[i];
          const err = Math.abs(diff);
          if (err <= snapTol && (!bestY || err < bestY.err)) {
            bestY = { err, diff, pos: peerYs[i] };
          }
        }
      }
    }
    const guides = [];
    const dx = bestX ? Math.round(rawDx + bestX.diff) : snapGrid(rawDx, step);
    const dy = lockY ? 0 : bestY ? Math.round(effDy + bestY.diff) : snapGrid(effDy, step);
    if (bestX) {
      guides.push({
        orientation: "vertical",
        position: bestX.pos,
        spanStart: groupBox.y + dy - 16,
        spanEnd: groupBox.y + groupBox.h + dy + 16,
      });
    }
    if (bestY) {
      guides.push({
        orientation: "horizontal",
        position: bestY.pos,
        spanStart: groupBox.x + dx - 16,
        spanEnd: groupBox.x + groupBox.w + dx + 16,
      });
    }
    return { dx, dy, guides };
  }

  function collectMultiDragAttachments(svg, movingIds, diagramKind) {
    const movingSet = new Set(movingIds);
    const nodeEls = [];
    const boxMap = new Map();
    for (const id of movingIds) {
      const box = lookupEndpointBox(svg, id);
      if (box) boxMap.set(id, box);
    }
    for (const el of queryAll(svg, "[data-node]")) {
      const raw = el.getAttribute("data-node") || "";
      const clean = raw.endsWith("_footer") ? raw.slice(0, -7) : raw;
      if (movingSet.has(clean)) {
        nodeEls.push({ el, id: clean, origTransform: el.getAttribute("transform") });
      }
    }

    const res = {
      movingSet,
      nodeEls,
      boxMap,
      seqLifelines: [],
      seqActivations: [],
      seqMsgs: [],
      branches: [],
      edges: [],
    };
    if (!svg) return res;

    if (diagramKind === "sequence") {
      for (const el of queryAll(svg, "[data-lifeline]")) {
        if (movingSet.has(el.getAttribute("data-lifeline"))) {
          res.seqLifelines.push({ el, origTransform: el.getAttribute("transform") });
        }
      }
      for (const el of queryAll(svg, "[data-activation]")) {
        if (movingSet.has(el.getAttribute("data-activation"))) {
          res.seqActivations.push({ el, origTransform: el.getAttribute("transform") });
        }
      }
      const msgMap = new Map();
      const ensureMsg = (key, fromId, toId) => {
        let rec = msgMap.get(key);
        if (!rec) {
          rec = {
            key,
            fromId,
            toId,
            bothMoving: movingSet.has(fromId) && movingSet.has(toId),
            paths: [],
            arrows: [],
            labels: [],
            origLine: null,
          };
          msgMap.set(key, rec);
        }
        return rec;
      };
      for (const el of queryAll(svg, "[data-from], [data-to]")) {
        const fromId = el.getAttribute("data-from");
        const toId = el.getAttribute("data-to");
        if (!movingSet.has(fromId) && !movingSet.has(toId)) continue;
        const key =
          el.getAttribute("data-edge") ||
          el.getAttribute("data-edge-halo") ||
          el.getAttribute("data-edge-pulse") ||
          el.getAttribute("data-edge-arrow") ||
          el.getAttribute("data-edge-label");
        if (!key) continue;
        const rec = ensureMsg(key, fromId, toId);
        if (el.getAttribute("data-edge-label")) {
          rec.labels.push({ el, origTransform: el.getAttribute("transform") });
        } else if (el.getAttribute("data-edge-arrow")) {
          rec.arrows.push({
            el,
            tag: String(el.tagName || el.tag || "").toLowerCase(),
            origPoints: el.getAttribute("points") || "",
            origTransform: el.getAttribute("transform"),
          });
        } else {
          const origD = el.getAttribute("d") || "";
          if (!rec.origLine) rec.origLine = parseHorizLineD(origD);
          rec.paths.push({ el, origD, origTransform: el.getAttribute("transform") });
        }
      }
      res.seqMsgs = Array.from(msgMap.values());
      return res;
    }

    for (const el of queryAll(svg, "[data-branch-from]")) {
      const fromId = el.getAttribute("data-branch-from");
      const toId = el.getAttribute("data-branch-to");
      if (!movingSet.has(fromId) && !movingSet.has(toId)) continue;
      const fromBox = lookupEndpointBox(svg, fromId);
      const toBox = lookupEndpointBox(svg, toId);
      if (!fromBox || !toBox) continue;
      res.branches.push({
        el,
        fromId,
        toId,
        bothMoving: movingSet.has(fromId) && movingSet.has(toId),
        fromBox,
        toBox,
        depth: Number(el.getAttribute("data-branch-depth")) || 2,
        origD: el.getAttribute("d") || "",
        origTransform: el.getAttribute("transform"),
      });
    }

    const edgeMap = new Map();
    const ensureEdge = (key, fromId, toId) => {
      let rec = edgeMap.get(key);
      if (!rec) {
        const bothMoving = movingSet.has(fromId) && movingSet.has(toId);
        rec = {
          key,
          fromId,
          toId,
          bothMoving,
          fromBox: lookupEndpointBox(svg, fromId),
          toBox: lookupEndpointBox(svg, toId),
          paths: [],
          labels: [],
        };
        edgeMap.set(key, rec);
      }
      return rec;
    };
    for (const el of queryAll(svg, "[data-from], [data-to]")) {
      const fromId = el.getAttribute("data-from");
      const toId = el.getAttribute("data-to");
      if (!movingSet.has(fromId) && !movingSet.has(toId)) continue;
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
    res.edges = Array.from(edgeMap.values()).filter((e) => e.bothMoving || (e.fromBox && e.toBox));
    return res;
  }

  function applyLiveMultiDragFrame(drag) {
    const dx = drag.snappedDx;
    const dy = drag.snappedDy;
    const att = drag.attachments;
    if (!att) return;

    for (const item of att.nodeEls) {
      item.el.setAttribute("transform", `translate(${dx}, ${drag.lockY ? 0 : dy})`);
    }
    for (const ring of queryAll(transformEl, "[data-studio-highlight]")) {
      if (ring.style) ring.style.transform = `translate(${dx}px, ${drag.lockY ? 0 : dy}px)`;
    }

    if (drag.diagramKind === "sequence") {
      for (const item of att.seqLifelines) item.el.setAttribute("transform", `translate(${dx}, 0)`);
      for (const item of att.seqActivations) item.el.setAttribute("transform", `translate(${dx}, 0)`);
      for (const msg of att.seqMsgs) {
        if (msg.bothMoving) {
          for (const p of msg.paths) p.el.setAttribute("transform", `translate(${dx}, 0)`);
          for (const a of msg.arrows) a.el.setAttribute("transform", `translate(${dx}, 0)`);
          for (const l of msg.labels) l.el.setAttribute("transform", `translate(${dx}, 0)`);
          continue;
        }
        if (!msg.origLine) continue;
        const origDir = msg.origLine.x2 >= msg.origLine.x1 ? 1 : -1;
        const origTipX = msg.origLine.x2 + origDir * 3.0;
        const newX1 = att.movingSet.has(msg.fromId) ? msg.origLine.x1 + dx : msg.origLine.x1;
        const newTipX = att.movingSet.has(msg.toId) ? origTipX + dx : origTipX;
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
        for (const l of msg.labels) l.el.setAttribute("transform", `translate(${labelDx.toFixed(1)}, 0)`);
      }
      return;
    }

    const shifted = (box, id) =>
      att.movingSet.has(id)
        ? { id, x: box.x + dx, y: box.y + dy, w: box.w, h: box.h }
        : box;

    for (const br of att.branches) {
      if (br.bothMoving) {
        br.el.setAttribute("transform", `translate(${dx}, ${dy})`);
      } else {
        br.el.setAttribute(
          "d",
          buildLiveMindmapBranchPath(shifted(br.fromBox, br.fromId), shifted(br.toBox, br.toId), br.depth)
        );
      }
    }

    for (const edge of att.edges) {
      if (edge.bothMoving) {
        for (const p of edge.paths) p.el.setAttribute("transform", `translate(${dx}, ${dy})`);
        for (const l of edge.labels) l.el.setAttribute("transform", `translate(${dx}, ${dy})`);
        continue;
      }
      const { d, midX, midY } = buildLiveOrthogonalPath(
        shifted(edge.fromBox, edge.fromId),
        shifted(edge.toBox, edge.toId)
      );
      for (const p of edge.paths) p.el.setAttribute("d", d);
      for (const l of edge.labels) {
        l.el.setAttribute(
          "transform",
          `translate(${(midX - l.origCx).toFixed(1)}, ${(midY - l.origCy).toFixed(1)})`
        );
      }
    }
  }

  function restoreLiveMultiDragAttachments(drag) {
    if (!drag || !drag.attachments) return;
    const att = drag.attachments;
    for (const item of att.nodeEls) restoreAttr(item.el, "transform", item.origTransform);
    for (const ring of queryAll(transformEl, "[data-studio-highlight]")) {
      if (ring.style) ring.style.transform = "";
    }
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
    for (const br of att.branches) {
      br.el.setAttribute("d", br.origD);
      restoreAttr(br.el, "transform", br.origTransform);
    }
    for (const edge of att.edges) {
      for (const p of edge.paths) {
        p.el.setAttribute("d", p.origD);
        restoreAttr(p.el, "transform", p.origTransform);
      }
      for (const l of edge.labels) restoreAttr(l.el, "transform", l.origTransform);
    }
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
      } else if (active && active.mode === "multi_drag") {
        applyLiveMultiDragFrame(active);
        renderGuides(active.guides);
      } else if (active && active.mode === "marquee") {
        renderMarquee(active.startStageX, active.startStageY, active.curStageX, active.curStageY);
      } else if (active && active.mode === "waypoint") {
        const curWp = active.waypoints[active.dragWpIdx];
        if (active.handleEl && curWp) {
          active.handleEl.setAttribute("cx", curWp.x.toFixed(1));
          active.handleEl.setAttribute("cy", curWp.y.toFixed(1));
        }
        const { d, midX, midY } = buildLiveWaypointPath(
          active.fromPt,
          active.fromSide,
          active.toPt,
          active.toSide,
          active.waypoints
        );
        for (const p of active.paths) p.el.setAttribute("d", d);
        for (const l of active.labels) {
          const ldx = midX - l.origCx;
          const ldy = midY - l.origCy;
          l.el.setAttribute("transform", `translate(${ldx.toFixed(1)}, ${ldy.toFixed(1)})`);
        }
      } else if (active && active.mode === "port_connect") {
        const targetBox = active.targetNodeId
          ? peers.find((p) => p.id === active.targetNodeId) || null
          : null;
        const endPt =
          targetBox && active.targetSide ? portOnSide(targetBox, active.targetSide) : active.curPt;
        const distFromStart = Math.hypot(
          active.curPt.x - active.startPt.x,
          active.curPt.y - active.startPt.y
        );
        renderConnectPreview({
          startPt: active.startPt,
          fromSide: active.fromSide,
          endPt,
          toSide: active.targetSide,
          targetBox,
          isDisconnect: false,
          showNewNodeHint: !targetBox && distFromStart >= 48,
        });
      } else if (active && active.mode === "endpoint_reconnect") {
        const targetBox = active.targetNodeId
          ? peers.find((p) => p.id === active.targetNodeId) || null
          : null;
        const endPt =
          targetBox && active.targetSide ? portOnSide(targetBox, active.targetSide) : active.curPt;
        renderConnectPreview({
          startPt: active.fixedEndPt,
          fromSide: active.fixedSide,
          endPt,
          toSide: active.targetSide,
          targetBox,
          isDisconnect: active.willDisconnect,
          showNewNodeHint: false,
        });
      } else if (connectMode && connectMode.curPt) {
        const fromBox = peers.find((p) => p.id === connectMode.fromId);
        if (fromBox) {
          const diagramKind = getDiagramKind(getSvg());
          const targetBox = connectMode.targetNodeId
            ? peers.find((p) => p.id === connectMode.targetNodeId) || null
            : null;
          const endPt =
            targetBox && connectMode.targetSide
              ? portOnSide(targetBox, connectMode.targetSide)
              : connectMode.curPt;
          const fromSide =
            connectMode.fromSide || inferSideBetweenBoxes(fromBox, endPt, diagramKind);
          const startPt = portOnSide(fromBox, fromSide);
          renderConnectPreview({
            startPt,
            fromSide,
            endPt,
            toSide: connectMode.targetSide,
            targetBox,
            isDisconnect: false,
            showNewNodeHint: false,
          });
        }
      } else {
        applyTransform();
      }
    });
  }

  function onPointerDown(event) {
    if (event.button !== 0 && event.button !== 1) return;
    // macOS Ctrl+Click triggers contextmenu; never start drag/pan or emit select_entity on pointerup!
    if (event.ctrlKey && event.button === 0) return;
    const targetEl = normalizeElement(event.target);

    if (connectMode && event.button === 0) {
      if (targetEl && typeof targetEl.closest === "function" && targetEl.closest("[data-studio-no-pan]")) {
        return;
      }
      event.preventDefault();
      const svg = getSvg();
      const diagramKind = getDiagramKind(svg);
      const pt = clientToSvg(event.clientX, event.clientY);
      const hit = findHitEntity(targetEl);
      const excludeSelf = allowsSelfLoop(diagramKind) ? null : connectMode.fromId;
      const peerHit =
        hit && hit.kind === "node" && (!excludeSelf || hit.id !== excludeSelf)
          ? {
              peer: peers.find((p) => p.id === hit.id) || null,
              side: null,
            }
          : findPeerAtPoint(pt, 10, excludeSelf, diagramKind);
      const fromId = connectMode.fromId;
      const fromBox = peers.find((p) => p.id === fromId);
      const explicitFromSide = connectMode.fromSide;
      cancelConnectMode();
      if (peerHit && peerHit.peer) {
        const toSide = peerHit.side || closestPortSide(peerHit.peer, pt, diagramKind);
        const fromSide =
          explicitFromSide ||
          (fromBox
            ? inferSideBetweenBoxes(fromBox, portOnSide(peerHit.peer, toSide), diagramKind)
            : null);
        dioxus.send({
          type: "connect_nodes_commit",
          from_id: fromId,
          to_id: peerHit.peer.id,
          from_side: fromSide,
          to_side: toSide,
        });
      }
      return;
    }

    const mmSvg =
      event.button === 0 && targetEl && typeof targetEl.closest === "function"
        ? targetEl.closest("[data-studio-minimap-svg]")
        : null;
    if (mmSvg && stage.contains(mmSvg)) {
      clearHoverFocus();
      portHoverNodeId = null;
      clearNodePorts();
      event.preventDefault();
      if (typeof stage.setPointerCapture === "function") {
        try {
          stage.setPointerCapture(event.pointerId);
        } catch {}
      }
      applyMinimapPointer(mmSvg, event.clientX, event.clientY);
      active = {
        mode: "minimap",
        pointerId: event.pointerId,
        mmSvg,
        startX: event.clientX,
        startY: event.clientY,
        moved: true,
      };
      scheduleFrame();
      return;
    }
    if (targetEl && typeof targetEl.closest === "function" && targetEl.closest("[data-studio-no-pan]")) {
      return;
    }

    if (typeof stage.getAttribute === "function" && stage.getAttribute("data-studio-readonly") === "true") {
      clearHoverFocus();
      event.preventDefault();
      if (typeof stage.setPointerCapture === "function") {
        try {
          stage.setPointerCapture(event.pointerId);
        } catch {}
      }
      const hit = event.button === 0 ? findHitEntity(targetEl) : null;
      active = {
        mode: "pan",
        pointerId: event.pointerId,
        startX: event.clientX,
        startY: event.clientY,
        startPanX: camera.pan_x,
        startPanY: camera.pan_y,
        moved: false,
        hitEntity: hit,
      };
      return;
    }

    clearHoverFocus();
    const portEl =
      event.button === 0 &&
      !spaceHeld &&
      targetEl &&
      typeof targetEl.closest === "function"
        ? targetEl.closest("[data-node-port]")
        : null;
    if (portEl && transformEl.contains(portEl)) {
      const fromId = portEl.getAttribute("data-port-node") || "";
      const fromSide = portEl.getAttribute("data-node-port") || "right";
      const fromBox = peers.find((p) => p.id === fromId);
      if (fromBox) {
        event.preventDefault();
        if (typeof stage.setPointerCapture === "function") {
          try {
            stage.setPointerCapture(event.pointerId);
          } catch {}
        }
        const startPt = portOnSide(fromBox, fromSide);
        clearNodePorts();
        active = {
          mode: "port_connect",
          pointerId: event.pointerId,
          fromId,
          fromSide,
          diagramKind: getDiagramKind(getSvg()),
          startX: event.clientX,
          startY: event.clientY,
          startPt,
          curPt: { x: startPt.x, y: startPt.y },
          targetNodeId: null,
          targetSide: null,
          moved: false,
        };
        return;
      }
    }

    const wpHandleEl =
      event.button === 0 &&
      !spaceHeld &&
      targetEl &&
      typeof targetEl.closest === "function"
        ? targetEl.closest("[data-edge-handle]")
        : null;
    if (wpHandleEl && transformEl.contains(wpHandleEl)) {
      const svg = getSvg();
      const edgeKey = wpHandleEl.getAttribute("data-edge-key") || "";
      const handleKind = wpHandleEl.getAttribute("data-edge-handle") || "";
      if (handleKind === "endpoint") {
        const edgeEl = queryAll(svg, ".specdraw-edge").find(
          (el) => el.getAttribute("data-edge") === edgeKey
        );
        if (edgeEl) {
          const end = wpHandleEl.getAttribute("data-edge-end") === "from" ? "from" : "to";
          let pts = parsePointList(edgeEl.getAttribute("data-edge-points"));
          if (pts.length < 2) {
            const line = parseHorizontalLineD(edgeEl.getAttribute("d") || "");
            if (line) pts = [{ x: line.x1, y: line.y }, { x: line.x2, y: line.y }];
          }
          if (pts.length >= 2) {
            event.preventDefault();
            if (typeof stage.setPointerCapture === "function") {
              try {
                stage.setPointerCapture(event.pointerId);
              } catch {}
            }
            const fromId = edgeEl.getAttribute("data-from") || "";
            const toId = edgeEl.getAttribute("data-to") || "";
            const origNodeId = end === "from" ? fromId : toId;
            const fixedNodeId = end === "from" ? toId : fromId;
            const startPt = end === "from" ? pts[0] : pts[pts.length - 1];
            const fixedEndPt = end === "from" ? pts[pts.length - 1] : pts[0];
            const fixedSide =
              end === "from"
                ? edgeEl.getAttribute("data-to-side") || null
                : edgeEl.getAttribute("data-from-side") || null;
            active = {
              mode: "endpoint_reconnect",
              pointerId: event.pointerId,
              edgeKey,
              end,
              origNodeId,
              fixedNodeId,
              fixedEndPt,
              fixedSide,
              diagramKind: getDiagramKind(svg),
              startX: event.clientX,
              startY: event.clientY,
              startPt,
              curPt: { x: startPt.x, y: startPt.y },
              targetNodeId: null,
              targetSide: null,
              willDisconnect: false,
              moved: false,
            };
            return;
          }
        }
      }
      const target = collectEdgeWaypointTarget(svg, edgeKey);
      if (target) {
        event.preventDefault();
        if (typeof stage.setPointerCapture === "function") {
          try {
            stage.setPointerCapture(event.pointerId);
          } catch {}
        }
        const startWpX = Number(wpHandleEl.getAttribute("cx")) || 0;
        const startWpY = Number(wpHandleEl.getAttribute("cy")) || 0;
        const waypoints = target.origWaypoints.map((p) => ({ x: p.x, y: p.y }));
        let dragWpIdx;
        if (handleKind === "insert") {
          const idx = clamp(Number(wpHandleEl.getAttribute("data-insert-idx")) || 0, 0, waypoints.length);
          waypoints.splice(idx, 0, { x: startWpX, y: startWpY });
          dragWpIdx = idx;
        } else {
          dragWpIdx = clamp(Number(wpHandleEl.getAttribute("data-wp-idx")) || 0, 0, Math.max(0, waypoints.length - 1));
        }
        active = {
          mode: "waypoint",
          pointerId: event.pointerId,
          edgeKey,
          startX: event.clientX,
          startY: event.clientY,
          moved: false,
          startWpX,
          startWpY,
          dragWpIdx,
          handleEl: wpHandleEl,
          waypoints,
          fromPt: target.fromPt,
          toPt: target.toPt,
          fromSide: target.fromSide,
          toSide: target.toSide,
          paths: target.paths,
          labels: target.labels,
        };
        return;
      }
    }

    const hit = findHitEntity(targetEl);
    const shouldDragNode = event.button === 0 && !spaceHeld && hit && hit.kind === "node";
    portHoverNodeId = null;
    clearNodePorts();

    event.preventDefault();
    if (typeof stage.setPointerCapture === "function") {
      try {
        stage.setPointerCapture(event.pointerId);
      } catch {}
    }

    if (shouldDragNode) {
      const svg = getSvg();
      const diagramKind = getDiagramKind(svg);
      const isMulti = multiSelectedIds.size >= 2 && multiSelectedIds.has(hit.id) && !event.shiftKey;
      if (isMulti) {
        const nodeIds = Array.from(multiSelectedIds);
        const boxes = nodeIds.map((id) => peers.find((p) => p.id === id)).filter(Boolean);
        let groupBox = null;
        if (boxes.length > 0) {
          let minX = Infinity;
          let minY = Infinity;
          let maxR = -Infinity;
          let maxB = -Infinity;
          for (const b of boxes) {
            minX = Math.min(minX, b.x);
            minY = Math.min(minY, b.y);
            maxR = Math.max(maxR, b.x + b.w);
            maxB = Math.max(maxB, b.y + b.h);
          }
          groupBox = { x: minX, y: minY, w: maxR - minX, h: maxB - minY };
        }
        active = {
          mode: "multi_drag",
          pointerId: event.pointerId,
          startX: event.clientX,
          startY: event.clientY,
          moved: false,
          shiftOnDown: Boolean(event.shiftKey),
          nodeId: hit.id,
          nodeIds,
          diagramKind,
          lockY: diagramKind === "sequence",
          groupBox,
          attachments: collectMultiDragAttachments(svg, nodeIds, diagramKind),
          snappedDx: 0,
          snappedDy: 0,
          guides: [],
        };
      } else {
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
          shiftOnDown: Boolean(event.shiftKey),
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
      }
    } else if (event.button === 0 && event.shiftKey && !spaceHeld) {
      const rect = typeof stage.getBoundingClientRect === "function" ? stage.getBoundingClientRect() : { left: 0, top: 0 };
      const sx = event.clientX - rect.left;
      const sy = event.clientY - rect.top;
      active = {
        mode: "marquee",
        pointerId: event.pointerId,
        startX: event.clientX,
        startY: event.clientY,
        startStageX: sx,
        startStageY: sy,
        curStageX: sx,
        curStageY: sy,
        stageRect: rect,
        moved: false,
        hit,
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
      if (connectMode) {
        const pt = clientToSvg(event.clientX, event.clientY);
        const diagramKind = getDiagramKind(getSvg());
        const excludeSelf = allowsSelfLoop(diagramKind) ? null : connectMode.fromId;
        const found = findPeerAtPoint(pt, 10, excludeSelf, diagramKind);
        connectMode.curPt = pt;
        connectMode.targetNodeId = found ? found.peer.id : null;
        connectMode.targetSide = found ? found.side : null;
        scheduleFrame();
        return;
      }
      const targetEl = normalizeElement(event.target);
      const portEl =
        targetEl && typeof targetEl.closest === "function"
          ? targetEl.closest("[data-node-port]")
          : null;
      if (portEl && transformEl.contains(portEl)) {
        const pNode = portEl.getAttribute("data-port-node") || null;
        if (portHoverNodeId !== pNode) {
          portHoverNodeId = pNode;
          syncNodePorts();
        }
        return;
      }
      const hit = findHitEntity(targetEl);
      if (hit && hit.kind === "node") {
        applyHoverFocus(hit.id);
        if (portHoverNodeId !== hit.id) {
          portHoverNodeId = hit.id;
          syncNodePorts();
        }
      } else {
        if (hoveredNodeId !== null) clearHoverFocus();
        if (portHoverNodeId !== null) {
          portHoverNodeId = null;
          syncNodePorts();
        }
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

    if (active.mode === "minimap") {
      applyMinimapPointer(active.mmSvg, event.clientX, event.clientY);
    } else if (active.mode === "port_connect") {
      const pt = clientToSvg(event.clientX, event.clientY);
      const excludeSelf = allowsSelfLoop(active.diagramKind) ? null : active.fromId;
      const found = findPeerAtPoint(pt, 10, excludeSelf, active.diagramKind);
      // Avoid instant accidental self-loop before pointer leaves the source node.
      const distStart = Math.hypot(pt.x - active.startPt.x, pt.y - active.startPt.y);
      const validFound =
        found && (found.peer.id !== active.fromId || distStart >= 28) ? found : null;
      active.curPt = pt;
      active.targetNodeId = validFound ? validFound.peer.id : null;
      active.targetSide = validFound ? validFound.side : null;
    } else if (active.mode === "endpoint_reconnect") {
      const pt = clientToSvg(event.clientX, event.clientY);
      const excludeSelf = allowsSelfLoop(active.diagramKind) ? null : active.fixedNodeId;
      const found = findPeerAtPoint(pt, 10, excludeSelf, active.diagramKind);
      active.curPt = pt;
      if (found) {
        active.targetNodeId = found.peer.id;
        active.targetSide = found.side;
        active.willDisconnect = false;
      } else {
        active.targetNodeId = null;
        active.targetSide = null;
        const distStart = Math.hypot(pt.x - active.startPt.x, pt.y - active.startPt.y);
        active.willDisconnect = distStart >= 24 && minDistanceToAnyPeer(pt) >= 32;
      }
    } else if (active.mode === "pan") {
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
    } else if (active.mode === "multi_drag") {
      const svgDx = screenDx / camera.zoom;
      const svgDy = screenDy / camera.zoom;
      const snapped = computeSnappedMultiDrag(
        active.groupBox,
        active.attachments.movingSet,
        svgDx,
        svgDy,
        active.lockY,
        Boolean(event.shiftKey),
        Boolean(event.altKey)
      );
      active.snappedDx = snapped.dx;
      active.snappedDy = snapped.dy;
      active.guides = snapped.guides;
    } else if (active.mode === "marquee") {
      active.curStageX = event.clientX - active.stageRect.left;
      active.curStageY = event.clientY - active.stageRect.top;
    } else if (active.mode === "waypoint") {
      const svgDx = screenDx / camera.zoom;
      const svgDy = screenDy / camera.zoom;
      const step = event.shiftKey ? SHIFT_GRID_STEP : gridStep;
      const nextX = snapGrid(active.startWpX + svgDx, step);
      const nextY = snapGrid(active.startWpY + svgDy, step);
      active.waypoints[active.dragWpIdx] = { x: nextX, y: nextY };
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
    clearMarquee();
    clearConnectPreview();

    if (state.mode === "port_connect") {
      if (cancelled) {
        syncNodePorts();
        return;
      }
      if (!state.moved) {
        startConnectMode(state.fromId, state.fromSide);
        return;
      }
      if (state.targetNodeId) {
        dioxus.send({
          type: "connect_nodes_commit",
          from_id: state.fromId,
          to_id: state.targetNodeId,
          from_side: state.fromSide,
          to_side: state.targetSide,
        });
      } else if (Math.hypot(state.curPt.x - state.startPt.x, state.curPt.y - state.startPt.y) >= 48) {
        dioxus.send({
          type: "connect_to_new_node_commit",
          from_id: state.fromId,
          svg_x: Math.round(state.curPt.x),
          svg_y: Math.round(state.curPt.y),
          from_side: state.fromSide,
        });
      }
      syncNodePorts();
      return;
    }

    if (state.mode === "endpoint_reconnect") {
      if (cancelled || !state.moved) {
        renderEdgeWaypointHandles();
        return;
      }
      if (state.targetNodeId && state.targetNodeId !== state.origNodeId) {
        dioxus.send({
          type: "reconnect_edge_commit",
          edge_key: state.edgeKey,
          end: state.end,
          new_node_id: state.targetNodeId,
        });
      } else if (state.willDisconnect) {
        dioxus.send({
          type: "disconnect_edge_commit",
          edge_key: state.edgeKey,
        });
      } else {
        renderEdgeWaypointHandles();
      }
      return;
    }

    if (state.mode === "minimap") {
      applyTransform();
      if (!cancelled) {
        dioxus.send({
          type: "viewport_commit",
          zoom: camera.zoom,
          pan_x: camera.pan_x,
          pan_y: camera.pan_y,
        });
      }
      return;
    }

    if (state.mode === "marquee") {
      if (cancelled || !state.moved) {
        return;
      }
      const minSx = Math.min(state.startStageX, state.curStageX);
      const maxSx = Math.max(state.startStageX, state.curStageX);
      const minSy = Math.min(state.startStageY, state.curStageY);
      const maxSy = Math.max(state.startStageY, state.curStageY);
      const svgX1 = (minSx - camera.pan_x) / camera.zoom;
      const svgY1 = (minSy - camera.pan_y) / camera.zoom;
      const svgX2 = (maxSx - camera.pan_x) / camera.zoom;
      const svgY2 = (maxSy - camera.pan_y) / camera.zoom;
      const matched = [];
      for (const peer of peers) {
        if (peer.x < svgX2 && peer.x + peer.w > svgX1 && peer.y < svgY2 && peer.y + peer.h > svgY1) {
          matched.push(peer.id);
        }
      }
      dioxus.send({ type: "marquee_select", node_ids: matched });
      return;
    }

    if (state.mode === "multi_drag") {
      if (cancelled || !state.moved) {
        restoreLiveMultiDragAttachments(state);
        if (!cancelled) {
          dioxus.send(
            state.shiftOnDown
              ? { type: "select_entity", entity_id: state.nodeId, entity_kind: "node", additive: true }
              : { type: "select_entity", entity_id: state.nodeId, entity_kind: "node" }
          );
        }
        return;
      }
      if (state.snappedDx !== 0 || state.snappedDy !== 0) {
        dioxus.send({
          type: "nodes_move_commit",
          node_ids: state.nodeIds,
          dx: state.snappedDx,
          dy: state.snappedDy,
        });
      } else {
        restoreLiveMultiDragAttachments(state);
      }
      return;
    }

    if (state.mode === "waypoint") {
      if (cancelled || !state.moved) {
        for (const p of state.paths) p.el.setAttribute("d", p.origD);
        for (const l of state.labels) restoreAttr(l.el, "transform", l.origTransform);
        renderEdgeWaypointHandles();
        return;
      }
      dioxus.send({
        type: "edge_waypoints_commit",
        edge_key: state.edgeKey,
        waypoints: state.waypoints.map((p) => [p.x, p.y]),
      });
      return;
    }

    if (state.mode === "drag") {
      const ring = getHighlightRing();
      if (ring) ring.style.transform = "";
      if (cancelled || !state.moved) {
        restoreLiveDragAttachments(state);
        if (!cancelled) {
          dioxus.send(
            state.shiftOnDown
              ? { type: "select_entity", entity_id: state.nodeId, entity_kind: "node", additive: true }
              : { type: "select_entity", entity_id: state.nodeId, entity_kind: "node" }
          );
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
        dioxus.send(
          state.shiftOnDown
            ? { type: "select_entity", entity_id: state.nodeId, entity_kind: "node", additive: true }
            : { type: "select_entity", entity_id: state.nodeId, entity_kind: "node" }
        );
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

  // Classifies wheel input into 2D trackpad pan vs pinch / Cmd+wheel / discrete mouse zoom.
  // Locks the active gesture mode until the wheel settles so fast trackpad swipes never flip to zoom.
  function classifyWheelGesture(event) {
    if (event.ctrlKey || event.metaKey) {
      return "zoom";
    }
    const dx = Number(event.deltaX) || 0;
    const dy = Number(event.deltaY) || 0;
    const mode = Number(event.deltaMode) || 0;
    if (dx !== 0) {
      wheelGestureMode = "pan";
      return "pan";
    }
    if (wheelGestureMode !== null) {
      return wheelGestureMode;
    }
    const isDiscreteMouseWheel =
      mode !== 0 || (Math.abs(dy) >= 100 && Number.isInteger(dy));
    wheelGestureMode = isDiscreteMouseWheel ? "zoom" : "pan";
    return wheelGestureMode;
  }

  // Strictly zero synchronous dioxus.send() calls inside wheel!
  function onWheel(event) {
    event.preventDefault();
    const dx = Number(event.deltaX) || 0;
    const dy = Number(event.deltaY) || 0;
    const mode = Number(event.deltaMode) || 0;
    const gesture = classifyWheelGesture(event);

    if (gesture === "pan") {
      if (event.shiftKey && dx === 0) {
        camera.pan_x -= dy;
      } else {
        camera.pan_x -= dx;
        camera.pan_y -= dy;
      }
    } else {
      const rect = stage.getBoundingClientRect();
      const cursorX = event.clientX - rect.left;
      const cursorY = event.clientY - rect.top;
      const rawDy = mode === 1 ? dy * 16 : mode === 2 ? dy * 240 : dy;
      const isPinch = Boolean(event.ctrlKey) && mode === 0 && Math.abs(rawDy) < 50;
      const sensitivity = isPinch ? 0.009 : 0.0018;
      const clampedDy = clamp(rawDy, -240, 240);
      const factor = Math.exp(-clampedDy * sensitivity);
      const svgX = (cursorX - camera.pan_x) / camera.zoom;
      const svgY = (cursorY - camera.pan_y) / camera.zoom;
      const nextZoom = clamp(camera.zoom * factor, MIN_ZOOM, MAX_ZOOM);
      camera.zoom = nextZoom;
      camera.pan_x = cursorX - svgX * nextZoom;
      camera.pan_y = cursorY - svgY * nextZoom;
    }
    scheduleFrame();

    if (wheelTimer !== null) clearTimeout(wheelTimer);
    wheelTimer = setTimeout(() => {
      wheelTimer = null;
      wheelGestureMode = null;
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
    if (connectMode) {
      cancelConnectMode();
      return;
    }
    clearHoverFocus();
    const hit = findHitEntity(event.target);
    const svgPt = clientToSvg(event.clientX, event.clientY);
    dioxus.send({
      type: "context_menu_request",
      client_x: event.clientX,
      client_y: event.clientY,
      svg_x: Math.round(svgPt.x * 10) / 10,
      svg_y: Math.round(svgPt.y * 10) / 10,
      entity_id: hit ? hit.id : null,
      entity_kind: hit ? hit.kind : null,
    });
  }

  function onDoubleClick(event) {
    const targetEl = normalizeElement(event.target);
    if (targetEl && typeof targetEl.closest === "function" && targetEl.closest("[data-studio-no-pan]")) {
      return;
    }
    const wpEl =
      targetEl && typeof targetEl.closest === "function"
        ? targetEl.closest('[data-edge-handle="waypoint"]')
        : null;
    if (wpEl && transformEl.contains(wpEl)) {
      const edgeKey = wpEl.getAttribute("data-edge-key") || "";
      const wpIdx = Number(wpEl.getAttribute("data-wp-idx"));
      const target = collectEdgeWaypointTarget(getSvg(), edgeKey);
      if (target && Number.isInteger(wpIdx) && wpIdx >= 0 && wpIdx < target.origWaypoints.length) {
        const remaining = target.origWaypoints.filter((_, idx) => idx !== wpIdx);
        dioxus.send({
          type: "edge_waypoints_commit",
          edge_key: edgeKey,
          waypoints: remaining.map((p) => [p.x, p.y]),
        });
      }
      return;
    }
    const hit = findHitEntity(targetEl);
    if (!hit) {
      dioxus.send({ type: "fit_request" });
      return;
    }
    if (hit.id) {
      dioxus.send({
        type: "edit_entity_label",
        entity_id: hit.id,
        entity_kind: hit.kind,
      });
    }
  }

  function onKeyDown(event) {
    if (event.code === "Escape") {
      if (active) {
        event.preventDefault();
        finishPointer({ pointerId: active.pointerId }, true);
        return;
      }
      if (connectMode) {
        event.preventDefault();
        cancelConnectMode();
        return;
      }
    }
    if (event.code === "Space" && !isEditableTarget(event.target)) {
      spaceHeld = true;
    }
  }

  function onKeyUp(event) {
    if (event.code === "Space") spaceHeld = false;
  }

  function setAnimationPaused(paused) {
    if (paused) stage.setAttribute("data-studio-paused", "true");
    else stage.removeAttribute("data-studio-paused");
  }

  function syncAnimationPause() {
    const hidden = Boolean(typeof document !== "undefined" && document.hidden);
    const unfocused = Boolean(
      typeof document !== "undefined" &&
      typeof document.hasFocus === "function" &&
      !document.hasFocus(),
    );
    setAnimationPaused(hidden || unfocused);
  }

  function onWindowBlur() {
    spaceHeld = false;
    clearHoverFocus();
    portHoverNodeId = null;
    clearNodePorts();
    cancelConnectMode();
    if (active) finishPointer({ pointerId: active.pointerId }, true);
    setAnimationPaused(true);
  }

  function onWindowFocus() {
    const hidden = Boolean(typeof document !== "undefined" && document.hidden);
    setAnimationPaused(hidden);
  }

  function onVisibilityChange() {
    syncAnimationPause();
  }

  function onPointerLeave() {
    if (!active) {
      clearHoverFocus();
      portHoverNodeId = null;
      syncNodePorts();
    }
  }

  const onPointerUp = (e) => finishPointer(e, false);
  const onPointerCancel = (e) => finishPointer(e, true);
  const onLostPointerCapture = (e) => {
    if (active && e.pointerId === active.pointerId) {
      finishPointer(e, true);
    }
  };

  // Zero-IPC synced scroll + Tab/Shift+Tab 2-space indent + discrete line-scroll sync for IR editor.
  let irAutoApplyTimer = null;

  function syncCodeEditorScroll(ta) {
    if (!ta || typeof ta.closest !== "function") return;
    const host = ta.closest("[data-studio-code-host]");
    if (!host) return;
    const pre = host.querySelector("[data-studio-code-pre]");
    const gutter = host.querySelector("[data-studio-code-gutter]");
    if (pre) {
      pre.scrollTop = ta.scrollTop || 0;
      pre.scrollLeft = ta.scrollLeft || 0;
    }
    if (gutter) {
      gutter.scrollTop = ta.scrollTop || 0;
    }
  }

  function scrollIrEditorToLine(lineNo) {
    if (typeof document === "undefined" || typeof document.querySelector !== "function") return;
    const line = Math.max(1, Math.floor(Number(lineNo) || 1));
    const applyScroll = () => {
      const ta = document.querySelector('[data-testid="studio-ir-editor"]');
      if (!ta) return;
      let lineHeight = 19;
      if (typeof window !== "undefined" && typeof window.getComputedStyle === "function") {
        const computed = window.getComputedStyle(ta);
        const parsed = computed ? Number.parseFloat(computed.lineHeight) : NaN;
        if (Number.isFinite(parsed) && parsed >= 10) {
          lineHeight = parsed;
        }
      }
      const viewH = Number(ta.clientHeight) || 320;
      const targetTop = Math.max(0, (line - 1) * lineHeight - viewH * 0.38);
      ta.scrollTop = Math.round(targetTop);
      syncCodeEditorScroll(ta);
    };
    applyScroll();
    requestAnimationFrame(() => {
      if (!stopped) applyScroll();
    });
  }

  function onDocumentScroll(e) {
    const target = e && e.target;
    const testId =
      target && typeof target.getAttribute === "function"
        ? target.getAttribute("data-testid")
        : null;
    if (testId === "studio-ir-editor" || testId === "studio-mermaid-input") {
      syncCodeEditorScroll(target);
    }
  }

  function onDocumentKeyDown(e) {
    const target = e && e.target;
    const testId =
      target && typeof target.getAttribute === "function"
        ? target.getAttribute("data-testid")
        : null;
    if (testId !== "studio-ir-editor" && testId !== "studio-mermaid-input") {
      return;
    }
    if (e.key !== "Tab" || e.metaKey || e.ctrlKey || e.altKey) return;
    e.preventDefault();
    const val = typeof target.value === "string" ? target.value : "";
    const start = Number(target.selectionStart) || 0;
    const end = Number(target.selectionEnd) || 0;
    if (!e.shiftKey) {
      target.value = val.slice(0, start) + "  " + val.slice(end);
      target.selectionStart = start + 2;
      target.selectionEnd = start + 2;
    } else {
      const lineStart = val.lastIndexOf("\n", Math.max(0, start - 1)) + 1;
      const prefix = val.slice(lineStart);
      let removeCount = 0;
      if (prefix.startsWith("  ")) removeCount = 2;
      else if (prefix.startsWith(" ") || prefix.startsWith("\t")) removeCount = 1;
      if (removeCount === 0) return;
      target.value = val.slice(0, lineStart) + val.slice(lineStart + removeCount);
      target.selectionStart = Math.max(lineStart, start - removeCount);
      target.selectionEnd = Math.max(lineStart, end - removeCount);
    }
    if (typeof target.dispatchEvent === "function" && typeof Event === "function") {
      target.dispatchEvent(new Event("input", { bubbles: true }));
    }
    syncCodeEditorScroll(target);
  }

  applyTransform();
  reportStageSize(true);
  syncAnimationPause();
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
  window.addEventListener("focus", onWindowFocus);
  if (typeof document !== "undefined" && typeof document.addEventListener === "function") {
    document.addEventListener("visibilitychange", onVisibilityChange);
    document.addEventListener("scroll", onDocumentScroll, true);
    document.addEventListener("keydown", onDocumentKeyDown);
  }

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
        multiSelectedIds = new Set(Array.isArray(cmd.selected_ids) ? cmd.selected_ids : []);
        applySelectionHighlight();
      } else if (cmd.type === "scroll_ir_line") {
        scrollIrEditorToLine(cmd.line);
      } else if (cmd.type === "start_connect_mode" && cmd.from_id) {
        startConnectMode(String(cmd.from_id), cmd.from_side || null);
      } else if (cmd.type === "cancel_connect_mode") {
        cancelConnectMode();
      } else if (cmd.type === "schedule_ir_auto_apply") {
        if (irAutoApplyTimer !== null) {
          clearTimeout(irAutoApplyTimer);
          irAutoApplyTimer = null;
        }
        const seq = Number(cmd.seq) || 0;
        const delayMs = clamp(Number(cmd.delay_ms) || 300, 50, 2000);
        irAutoApplyTimer = setTimeout(() => {
          irAutoApplyTimer = null;
          if (!stopped) {
            dioxus.send({ type: "ir_auto_apply_due", seq });
          }
        }, delayMs);
      }
    }
  })();

  let observer = null;
  let resolveLifecycle = null;
  function cleanup() {
    if (stopped) return;
    stopped = true;
    if (stage.__specdrawViewportCleanup === cleanup) {
      delete stage.__specdrawViewportCleanup;
    }
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    if (wheelTimer !== null) {
      clearTimeout(wheelTimer);
      wheelTimer = null;
    }
    wheelGestureMode = null;
    if (resizeTimer !== null) {
      clearTimeout(resizeTimer);
      resizeTimer = null;
    }
    if (irAutoApplyTimer !== null) {
      clearTimeout(irAutoApplyTimer);
      irAutoApplyTimer = null;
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
    window.removeEventListener("focus", onWindowFocus);
    if (typeof document !== "undefined" && typeof document.removeEventListener === "function") {
      document.removeEventListener("visibilitychange", onVisibilityChange);
      document.removeEventListener("scroll", onDocumentScroll, true);
      document.removeEventListener("keydown", onDocumentKeyDown);
    }
    if (resolveLifecycle) {
      const r = resolveLifecycle;
      resolveLifecycle = null;
      r();
    }
  }
  stage.__specdrawViewportCleanup = cleanup;

  await new Promise((resolve) => {
    resolveLifecycle = resolve;
    observer = new MutationObserver((records) => {
      if (records.some((r) => r.removedNodes.length > 0) && !stage.isConnected) {
        cleanup();
      }
    });
    const observeTarget = stage.parentElement || document.documentElement;
    observer.observe(observeTarget, {
      subtree: !stage.parentElement,
      childList: true,
    });
  });

  cleanup();
}
