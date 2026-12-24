export async function run(dioxus) {
  const init = await dioxus.recv();
  if (!init || init.type !== "init") return;

  const stage = document.querySelector(`[data-studio-stage="${init.stage_id}"]`);
  if (!stage) return;
  const transformEl = stage.querySelector("[data-studio-transform]");
  if (!transformEl) return;

  const MIN_ZOOM = 0.15;
  const MAX_ZOOM = 4.0;
  const CLICK_THRESHOLD_PX = 3.0;
  const WHEEL_COMMIT_MS = 180;
  const RESIZE_DEBOUNCE_MS = 100;

  let camera = {
    zoom: clamp(Number(init.camera?.zoom) || 1.0, MIN_ZOOM, MAX_ZOOM),
    pan_x: Number(init.camera?.pan_x) || 0.0,
    pan_y: Number(init.camera?.pan_y) || 0.0,
  };
  let gridStep = Number(init.grid_step) || 8.0;
  let snapTol = Number(init.snap_tol) || 6.0;
  let peers = Array.isArray(init.peers) ? init.peers : [];

  let active = null; // { mode: "pan" | "drag", pointerId, startX, startY, moved, ... }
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

  function snapGrid(delta) {
    return gridStep > 0 ? Math.round(delta / gridStep) * gridStep : Math.round(delta);
  }

  function applyTransform() {
    transformEl.style.transform = `matrix(${camera.zoom.toFixed(4)}, 0, 0, ${camera.zoom.toFixed(4)}, ${camera.pan_x.toFixed(2)}, ${camera.pan_y.toFixed(2)})`;
  }

  function getSvg() {
    return transformEl.querySelector("svg");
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

  function computeSnappedDrag(targetBox, nodeId, rawDx, rawDy) {
    if (!targetBox) {
      return { dx: snapGrid(rawDx), dy: snapGrid(rawDy), guides: [] };
    }
    const candX = targetBox.x + rawDx;
    const candY = targetBox.y + rawDy;
    const tXs = [candX, candX + targetBox.w * 0.5, candX + targetBox.w];
    const tYs = [candY, candY + targetBox.h * 0.5, candY + targetBox.h];

    let bestX = null;
    let bestY = null;
    for (const peer of peers) {
      if (peer.id === nodeId) continue;
      const pXs = [peer.x, peer.x + peer.w * 0.5, peer.x + peer.w];
      for (const tx of tXs) {
        for (const px of pXs) {
          const diff = px - tx;
          const err = Math.abs(diff);
          if (err <= snapTol && (!bestX || err < bestX.err)) {
            bestX = { err, diff, pos: px, minY: Math.min(peer.y, candY), maxY: Math.max(peer.y + peer.h, candY + targetBox.h) };
          }
        }
      }
      const pYs = [peer.y, peer.y + peer.h * 0.5, peer.y + peer.h];
      for (const ty of tYs) {
        for (const py of pYs) {
          const diff = py - ty;
          const err = Math.abs(diff);
          if (err <= snapTol && (!bestY || err < bestY.err)) {
            bestY = { err, diff, pos: py, minX: Math.min(peer.x, candX), maxX: Math.max(peer.x + peer.w, candX + targetBox.w) };
          }
        }
      }
    }

    const guides = [];
    const dx = bestX ? Math.round(rawDx + bestX.diff) : snapGrid(rawDx);
    if (bestX) {
      guides.push({
        orientation: "vertical",
        position: bestX.pos,
        span_start: bestX.minY - 12,
        span_end: bestX.maxY + 12,
      });
    }
    const dy = bestY ? Math.round(rawDy + bestY.diff) : snapGrid(rawDy);
    if (bestY) {
      guides.push({
        orientation: "horizontal",
        position: bestY.pos,
        span_start: bestY.minX - 12,
        span_end: bestY.maxX + 12,
      });
    }
    return { dx, dy, guides };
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
        active.nodeEl.setAttribute("transform", `translate(${active.snappedDx}, ${active.snappedDy})`);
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

    const hit = findHitEntity(event.target);
    const shouldDragNode = event.button === 0 && !spaceHeld && hit && hit.kind === "node";

    event.preventDefault();
    if (typeof stage.setPointerCapture === "function") {
      try {
        stage.setPointerCapture(event.pointerId);
      } catch {}
    }

    if (shouldDragNode) {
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
        targetBox,
        matchesHighlight,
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
    if (!active || event.pointerId !== active.pointerId) return;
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
      const snapped = computeSnappedDrag(active.targetBox, active.nodeId, svgDx, svgDy);
      active.snappedDx = snapped.dx;
      active.snappedDy = snapped.dy;
      active.guides = snapped.guides;
    }
    scheduleFrame();
  }

  function finishPointer(event, cancelled) {
    if (!active || event.pointerId !== active.pointerId) return;
    const state = active;
    active = null;

    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    if (typeof stage.releasePointerCapture === "function") {
      try {
        if (typeof stage.hasPointerCapture !== "function" || stage.hasPointerCapture(event.pointerId)) {
          stage.releasePointerCapture(event.pointerId);
        }
      } catch {}
    }

    clearGuides();

    if (state.mode === "drag") {
      const ring = getHighlightRing();
      if (ring) ring.style.transform = "";
      if (cancelled || !state.moved) {
        if (state.nodeEl) state.nodeEl.removeAttribute("transform");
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
        dioxus.send({
          type: "node_drag_commit",
          node_id: state.nodeId,
          dx: state.snappedDx,
          dy: state.snappedDy,
        });
      } else {
        if (state.nodeEl) state.nodeEl.removeAttribute("transform");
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
    if (event.code === "Space" && !isEditableTarget(event.target)) {
      spaceHeld = true;
    }
  }

  function onKeyUp(event) {
    if (event.code === "Space") spaceHeld = false;
  }

  function onWindowBlur() {
    spaceHeld = false;
  }

  const onPointerUp = (e) => finishPointer(e, false);
  const onPointerCancel = (e) => finishPointer(e, true);

  applyTransform();
  reportStageSize(true);
  stage.addEventListener("pointerdown", onPointerDown);
  stage.addEventListener("pointermove", onPointerMove);
  stage.addEventListener("pointerup", onPointerUp);
  stage.addEventListener("pointercancel", onPointerCancel);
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

  // Listen for imperative Rust commands (SetCamera / UpdatePeers) without blocking unmount.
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
      }
    }
  })();

  await new Promise((resolve) => {
    const observer = new MutationObserver((records) => {
      if (records.some((r) => r.removedNodes.length > 0) && !stage.isConnected) {
        observer.disconnect();
        resolve();
      }
    });
    observer.observe(document.documentElement, { subtree: true, childList: true });
  });

  stopped = true;
  if (rafId !== null) cancelAnimationFrame(rafId);
  if (wheelTimer !== null) clearTimeout(wheelTimer);
  if (resizeTimer !== null) clearTimeout(resizeTimer);
  if (resizeObserver) resizeObserver.disconnect();
  stage.removeEventListener("pointerdown", onPointerDown);
  stage.removeEventListener("pointermove", onPointerMove);
  stage.removeEventListener("pointerup", onPointerUp);
  stage.removeEventListener("pointercancel", onPointerCancel);
  stage.removeEventListener("wheel", onWheel);
  stage.removeEventListener("contextmenu", onContextMenu);
  stage.removeEventListener("dblclick", onDoubleClick);
  window.removeEventListener("keydown", onKeyDown);
  window.removeEventListener("keyup", onKeyUp);
  window.removeEventListener("blur", onWindowBlur);
}
