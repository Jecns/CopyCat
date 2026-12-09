/**
 * CopyCat · 原角色动作扩展
 *
 * The original cat is still rendered by the existing Canvas engine. This module
 * only drives its pose and adds small, hand-drawn props/effects around it.
 */
const DIAGNOSTIC_BUILD = "interactive-yarn-play-v14-upper-body-20261209";
function installCatActions(bridge) {
  if (bridge?.model && bridge?.renderer) {
  const { model, renderer } = bridge;
  const actionCatalog = {
    drink: { label: "喝水", status: "正在喝水", duration: 7600 },
    eat: { label: "吃东西", status: "正在吃东西", duration: 7200 },
    roll: { label: "打滚", status: "开心打滚", duration: 6800 },
    cuddle: { label: "撒娇", status: "正在撒娇", duration: 6500 },
    nap: { label: "打瞌睡", status: "睡得香香", duration: 10000 },
    stretch: { label: "伸懒腰", status: "伸个懒腰", duration: 5600 },
    play: { label: "玩毛线球", status: "拖动毛线球", duration: 30000 },
  };

  let activeAction = null;
  let suppressedInputEvents = 0;
  const diagnostics = {
    status: "installed",
    clicks: 0,
    updates: 0,
    draws: 0,
    lastPose: "none",
    lastAction: null,
    lastComposedAction: "none",
    lastDrawAction: "none",
    lastActionDrawPose: null,
    lastTargetAlignment: null,
    peakActionPose: null,
    lastError: "",
    meowAudioAttempts: 0,
    meowAudioStatus: "idle",
  };
  const diagnosticEvents = [];
  function recordDiagnostic(type, detail = {}) {
    diagnosticEvents.push({ at: new Date().toISOString(), type, ...detail });
    if (diagnosticEvents.length > 80) diagnosticEvents.shift();
  }
  function collectDiagnosticReport() {
    const canvas = typeof document !== "undefined" ? document.querySelector?.("canvas") : null;
    return {
      project: "Jecns/CopyCat",
      diagnosticBuild: DIAGNOSTIC_BUILD,
      scriptUrl: typeof document !== "undefined" ? (document.querySelector?.('script[src*="cat-actions-v13.js"]')?.src || "") : "",
      capturedAt: new Date().toISOString(),
      page: typeof location !== "undefined" ? location.href : "unknown",
      userAgent: typeof navigator !== "undefined" ? navigator.userAgent : "unknown",
      viewport: { width: window.innerWidth || 0, height: window.innerHeight || 0, devicePixelRatio: window.devicePixelRatio || 1 },
      canvas: canvas ? { width: canvas.width, height: canvas.height, clientWidth: canvas.clientWidth, clientHeight: canvas.clientHeight } : null,
      status: window.__copyCatActionStatus || diagnostics.status,
      ...diagnostics,
      suppressedInputEvents,
      active: activeAction ? { ...activeAction } : null,
      bridge: !!(window.__copyCatActionBridge?.model && window.__copyCatActionBridge?.renderer),
      modelUpdateWrapped: !!window.__copyCatActions,
      events: diagnosticEvents.slice(-80),
    };
  }
  function submitDiagnosticReport() {
    const report = collectDiagnosticReport();
    const body = [
      "## 自动诊断报告",
      "",
      "请根据以下浏览器运行数据排查猫咪动作不可见的问题。此报告由页面诊断按钮生成。",
      "",
      "```json",
      JSON.stringify(report, null, 2),
      "```",
    ].join("\n");
    const url = "https://github.com/Jecns/CopyCat/issues/new?title=" +
      encodeURIComponent("[动作故障诊断] " + (report.active?.name || "动作不可见") + " - " + report.capturedAt) +
      "&body=" + encodeURIComponent(body) +
      "&labels=bug";
    window.open(url, "_blank", "noopener,noreferrer");
  }
  function publishDiagnostics() {
    window.__copyCatActionDiagnostics = collectDiagnosticReport();
    if (typeof document === "undefined" || !document.getElementById || !document.createElement || !document.body) return;
    let panel = document.getElementById("copycat-action-diagnostics");
    if (!panel) {
      panel = document.createElement("div");
      panel.id = "copycat-action-diagnostics";
      document.body.appendChild(panel);
    }
    panel.style.cssText = "position:fixed;z-index:2147483647;left:8px;bottom:8px;max-width:calc(100vw - 16px);padding:8px 10px;border:2px solid #78916d;border-radius:8px;background:#fffbea;color:#253322;font:12px/1.45 ui-monospace,monospace;white-space:pre-wrap;pointer-events:auto;box-shadow:0 2px 10px #0005";
    let summary = document.getElementById("copycat-action-diagnostics-summary");
    if (!summary) {
      summary = document.createElement("pre");
      summary.id = "copycat-action-diagnostics-summary";
      summary.style.cssText = "display:block;margin:0 0 7px;padding:0;color:#253322;font:inherit;white-space:pre-wrap";
      panel.appendChild(summary);
    }
    let button = document.getElementById("copycat-action-diagnostics-submit");
    if (!button) {
      button = document.createElement("button");
      button.id = "copycat-action-diagnostics-submit";
      button.type = "button";
      button.textContent = "提交诊断日志到 GitHub";
      button.style.cssText = "display:block;position:relative;z-index:2147483647;visibility:visible;opacity:1;padding:7px 11px;border:1px solid #526b49;border-radius:6px;background:#dcebd2;color:#20351b;cursor:pointer;font:600 12px/1.4 sans-serif;pointer-events:auto";
      button.addEventListener("click", submitDiagnosticReport);
      panel.appendChild(button);
    }
    const active = activeAction ? activeAction.name : "none";
    summary.textContent = "CopyCat 动作诊断\n扩展: " + diagnostics.status +
      " | 点击: " + diagnostics.clicks +
      " | 更新: " + diagnostics.updates +
      " | 绘制: " + diagnostics.draws +
      "\n动作: " + active + " | 姿态: " + diagnostics.lastPose +
      "\n组合姿态: " + diagnostics.lastComposedAction + " | 绘制收到: " + diagnostics.lastDrawAction +
      (diagnostics.lastError ? "\n错误: " + diagnostics.lastError : "");
  }
  publishDiagnostics();
  const clamp = (value, min = 0, max = 1) => Math.max(min, Math.min(max, value));
  const smooth = (value) => {
    const t = clamp(value);
    return t * t * (3 - 2 * t);
  };
  const pulse = (time, speed = 1) => (Math.sin(time * speed) + 1) / 2;

  // The yarn ball lives in the same 564x480 scene coordinates as the cat.
  // Pointer coordinates are transformed through the renderer's current Canvas matrix.
  const yarnBall = {
    x: 350, y: 326, radius: 16, rotation: 0,
    dragging: false, pointerId: null, offsetX: 0, offsetY: 0,
  };
  let sceneTransform = null;
  const originalCanvasCursor = renderer.canvas?.style?.cursor ?? "";

  function endYarnDrag() {
    yarnBall.dragging = false;
    yarnBall.pointerId = null;
    if (renderer.canvas?.style) renderer.canvas.style.cursor = originalCanvasCursor;
  }

  function pointerToScene(event) {
    const canvas = renderer.canvas || renderer.ctx?.canvas;
    const rect = canvas?.getBoundingClientRect?.();
    if (!canvas || !rect?.width || !rect?.height) return null;
    const pixelX = (event.clientX - rect.left) * (canvas.width / rect.width);
    const pixelY = (event.clientY - rect.top) * (canvas.height / rect.height);
    const transform = sceneTransform || renderer.ctx.getTransform?.();
    if (!transform) return { x: pixelX, y: pixelY };
    const determinant = transform.a * transform.d - transform.b * transform.c;
    if (!Number.isFinite(determinant) || Math.abs(determinant) < 1e-8) return null;
    const dx = pixelX - transform.e;
    const dy = pixelY - transform.f;
    return {
      x: (transform.d * dx - transform.c * dy) / determinant,
      y: (-transform.b * dx + transform.a * dy) / determinant,
    };
  }

  function constrainYarnPosition(point) {
    // Keep the ball inside the visible play area and within one foreleg's reach.
    let x = Math.max(228, Math.min(420, point.x));
    let y = Math.max(258, Math.min(390, point.y));
    const shoulders = [{ x: 200, y: 211 }, { x: 265, y: 211 }];
    let shoulder = shoulders[0];
    let distance = Infinity;
    for (const candidate of shoulders) {
      const nextDistance = Math.hypot(x - candidate.x, y - candidate.y);
      if (nextDistance < distance) {
        shoulder = candidate;
        distance = nextDistance;
      }
    }
    const maxReach = 145;
    if (distance > maxReach) {
      const scale = maxReach / distance;
      x = shoulder.x + (x - shoulder.x) * scale;
      y = shoulder.y + (y - shoulder.y) * scale;
    }
    return { x, y };
  }

  function handleYarnPointer(event) {
    if (!activeAction || activeAction.name !== "play" || !event.type.startsWith("pointer")) return;
    const point = pointerToScene(event);
    const pointerId = event.pointerId ?? 1;

    if (event.type === "pointerdown" && event.button === 0 && point &&
        Math.hypot(point.x - yarnBall.x, point.y - yarnBall.y) <= yarnBall.radius + 12) {
      yarnBall.dragging = true;
      yarnBall.pointerId = pointerId;
      yarnBall.offsetX = point.x - yarnBall.x;
      yarnBall.offsetY = point.y - yarnBall.y;
      renderer.canvas?.setPointerCapture?.(pointerId);
      if (renderer.canvas?.style) renderer.canvas.style.cursor = "grabbing";
      recordDiagnostic("yarn-drag-start", { x: yarnBall.x, y: yarnBall.y });
    } else if (event.type === "pointermove" && yarnBall.dragging &&
               (yarnBall.pointerId === null || pointerId === yarnBall.pointerId) && point) {
      const next = constrainYarnPosition({
        x: point.x - yarnBall.offsetX,
        y: point.y - yarnBall.offsetY,
      });
      const dx = next.x - yarnBall.x;
      const dy = next.y - yarnBall.y;
      yarnBall.x = next.x;
      yarnBall.y = next.y;
      yarnBall.rotation += dx * 0.035 + dy * 0.012;
    } else if ((event.type === "pointerup" || event.type === "pointercancel") &&
               yarnBall.dragging &&
               (yarnBall.pointerId === null || pointerId === yarnBall.pointerId)) {
      endYarnDrag();
      recordDiagnostic("yarn-drag-end", { x: yarnBall.x, y: yarnBall.y });
    } else if (event.type === "pointermove" && point && renderer.canvas?.style && !yarnBall.dragging) {
      const overBall = Math.hypot(point.x - yarnBall.x, point.y - yarnBall.y) <= yarnBall.radius + 12;
      renderer.canvas.style.cursor = overBall ? "grab" : originalCanvasCursor;
    }
  }

  function getYarnPawTarget() {
    const shoulders = [
      { side: "left", shoulder: { x: 200, y: 211 }, base: { x: 209, y: 322 } },
      { side: "right", shoulder: { x: 265, y: 211 }, base: { x: 250, y: 323 } },
    ];
    let best = shoulders[0];
    let bestDistance = Infinity;
    for (const candidate of shoulders) {
      const distance = Math.hypot(yarnBall.x - candidate.shoulder.x, yarnBall.y - candidate.shoulder.y);
      if (distance < bestDistance) {
        best = candidate;
        bestDistance = distance;
      }
    }
    const dx = yarnBall.x - best.shoulder.x;
    const dy = yarnBall.y - best.shoulder.y;
    const length = Math.max(1, Math.hypot(dx, dy));
    const ux = dx / length;
    const uy = dy / length;
    return {
      ...best,
      target: {
        x: yarnBall.x - ux * (yarnBall.radius + 2),
        y: yarnBall.y - uy * (yarnBall.radius + 2),
      },
    };
  }

  // CC0 cat recording: "cat meow" by tuberatanka (Freesound), distributed by Slap Alert.
  // Use one short real cat vocalization rather than a synthetic imitation.
  const CUDDLE_MEOW_URL = "https://slapalert.com/assets/sounds/cat-meow.ec5984ee.mp3";
  let cuddleMeowAudio = null;
  function playCuddleMeow() {
    try {
      if (typeof Audio === "undefined") {
        diagnostics.meowAudioStatus = "audio-unavailable";
        return;
      }
      if (!cuddleMeowAudio) {
        cuddleMeowAudio = new Audio(CUDDLE_MEOW_URL);
        cuddleMeowAudio.preload = "auto";
        cuddleMeowAudio.volume = 0.62;
      }
      cuddleMeowAudio.pause();
      cuddleMeowAudio.currentTime = 0;
      const playback = cuddleMeowAudio.play();
      diagnostics.meowAudioAttempts += 1;
      diagnostics.meowAudioStatus = "play-requested";
      recordDiagnostic("cuddle-meow-play", { attempt: diagnostics.meowAudioAttempts });
      if (playback && typeof playback.catch === "function") {
        playback.catch((error) => {
          diagnostics.meowAudioStatus = "blocked-or-unavailable";
          recordDiagnostic("cuddle-meow-failed", {
            message: String(error?.message || error || "audio playback failed"),
          });
          publishDiagnostics();
        });
      }
    } catch (error) {
      diagnostics.meowAudioStatus = "blocked-or-unavailable";
      recordDiagnostic("cuddle-meow-failed", {
        message: String(error?.message || error || "audio playback failed"),
      });
    }
  }
  function stopCuddleMeow() {
    if (!cuddleMeowAudio) return;
    try {
      cuddleMeowAudio.pause();
      cuddleMeowAudio.currentTime = 0;
    } catch (_) {
      // Audio cleanup must never interrupt a cat action.
    }
  }

  function startAction(name) {
    if (activeAction?.name === "cuddle" && name !== "cuddle") stopCuddleMeow();
    if (activeAction?.name === "play" && name !== "play") endYarnDrag();
    if (name === "idle") {
      activeAction = null;
      bridge.requestFrame?.();
      return;
    }
    const definition = actionCatalog[name];
    if (!definition) return;
    const startedAt = Date.now();
    if (name === "play") {
      endYarnDrag();
      yarnBall.x = 350;
      yarnBall.y = 326;
      yarnBall.rotation = 0;
    }
    diagnostics.clicks += 1;
    activeAction = { name, startedAt, duration: definition.duration, meowPlayed: false };
    diagnostics.lastAction = { name, startedAt: new Date(startedAt).toISOString(), duration: definition.duration };
    diagnostics.lastComposedAction = "pending";
    diagnostics.lastDrawAction = "pending";
    recordDiagnostic("action-start", { action: name, duration: definition.duration });
    publishDiagnostics();
    model.lastAction = startedAt;
    model.pose.active = true;
    model.pose.sleeping = false;
    bridge.requestFrame?.();
  }

  // During scripted actions, suppress user input before it reaches the cat app.
  // The lock covers pointer/mouse movement, clicks and keyboard activity.
  // It is released automatically when the current action expires.
  const lockedInputTypes = [
    "pointermove", "pointerdown", "pointerup", "pointercancel",
    "mousemove", "mousedown", "mouseup", "click", "dblclick", "wheel",
    "keydown", "keyup", "keypress",
  ];
  const suppressUserInput = (event) => {
    if (!activeAction) return;
    // Keep action controls usable so the user can switch or stop play at any time.
    if (activeAction.name === "play" && event.target?.closest?.("[data-cat-action]")) return;
    if (activeAction.name === "play" && event.type.startsWith("pointer")) handleYarnPointer(event);
    suppressedInputEvents += 1;
    if (event.cancelable) event.preventDefault();
    event.stopImmediatePropagation();
    if (suppressedInputEvents === 1 || suppressedInputEvents % 25 === 0) {
      recordDiagnostic("user-input-suppressed", {
        action: activeAction.name,
        eventType: event.type,
        count: suppressedInputEvents,
      });
      publishDiagnostics();
    }
  };
  lockedInputTypes.forEach((type) => window.addEventListener(type, suppressUserInput, true));
  window.addEventListener("blur", endYarnDrag);

  // Keep the app's 60fps animation loop awake only while an interaction is active.
  // The host app does not send DOM mouse/keyboard events to the model. It sends
  // complete input frames through model.receive(). Freeze those frames during
  // food/water interactions and yarn play so input cannot pull the cat's gaze around.
  const receiveInputFrame = typeof model.receive === "function" ? model.receive.bind(model) : null;
  if (receiveInputFrame) {
    model.receive = (frame, now) => {
      const safetyOverride = frame?.privacy || frame?.systemPrivacy || frame?.paused ||
        model.settings?.privacyMode || model.settings?.paused;
      if (activeAction && ["drink", "eat", "play"].includes(activeAction.name) && !safetyOverride) {
        diagnostics.suppressedInputFrames = (diagnostics.suppressedInputFrames || 0) + 1;
        if (diagnostics.suppressedInputFrames === 1 || diagnostics.suppressedInputFrames % 20 === 0) {
          recordDiagnostic("input-frame-suppressed", {
            action: activeAction.name,
            count: diagnostics.suppressedInputFrames,
            cursor: frame?.cursor ? { x: frame.cursor.x, y: frame.cursor.y } : null,
          });
          publishDiagnostics();
        }
        return;
      }
      return receiveInputFrame(frame, now);
    };
  }

  const updateModel = model.update.bind(model);
  model.update = (delta, now = Date.now()) => {
    // The base engine mutates model.pose in place and intentionally returns undefined.
    // Read the authoritative pose after updating; never treat the return value as a pose.
    updateModel(delta, now);
    diagnostics.updates += 1;
    if (diagnostics.updates === 1) recordDiagnostic("model-update-first", { delta, now });
    const pose = model.pose;
    if (activeAction) {
      if (now - activeAction.startedAt >= activeAction.duration) {
        recordDiagnostic("action-finished", { action: activeAction.name, elapsed: now - activeAction.startedAt });
        if (activeAction.name === "play") endYarnDrag();
        activeAction = null;
      } else {
        pose.active = true;
        if (activeAction.name === "cuddle" && !activeAction.meowPlayed &&
            now - activeAction.startedAt >= activeAction.duration * 0.56) {
          activeAction.meowPlayed = true;
          playCuddleMeow();
        }
      }
    }
    // Inject the action into the model's returned pose, which is the exact
    // object consumed by the app's animation loop and Canvas renderer.
    const composedPose = makeActionPose(pose, now);
    if (composedPose.action) {
      diagnostics.lastComposedAction = composedPose.action;
      diagnostics.lastPose = composedPose.action +
        " / head=" + Math.round(composedPose.headLean.x) + "," + Math.round(composedPose.headLean.y) +
        " / trunk=" + Math.round(composedPose.trunk.x) + "," + Math.round(composedPose.trunk.y);
      if (!diagnostics.peakActionPose || composedPose.actionStrength > diagnostics.peakActionPose.actionStrength) {
        diagnostics.peakActionPose = {
          action: composedPose.action,
          actionElapsed: composedPose.actionElapsed,
          actionStrength: composedPose.actionStrength,
          headLean: { ...composedPose.headLean },
          trunk: { ...composedPose.trunk },
          left: { x: composedPose.left.x, y: composedPose.left.y },
          right: { x: composedPose.right.x, y: composedPose.right.y },
          headYaw: composedPose.headYaw,
          headPitch: composedPose.headPitch,
        };
      }
      if (diagnosticEvents.filter((event) => event.type === "action-pose-composed").length === 0) {
        recordDiagnostic("action-pose-composed", {
          action: composedPose.action,
          actionElapsed: composedPose.actionElapsed,
          headLean: { ...composedPose.headLean },
          trunk: { ...composedPose.trunk },
        });
      }
    }
    if (diagnostics.updates % 10 === 0) publishDiagnostics();
    return composedPose;
  };

  function makeActionPose(source, now) {
    if (!activeAction) return source;
    const elapsed = Math.max(0, now - activeAction.startedAt);
    const progress = clamp(elapsed / activeAction.duration);
    const approach = smooth(progress / (activeAction.name === "play" ? 0.06 : 0.2));
    const settle = 1 - smooth((progress - 0.76) / 0.24);
    const strength = approach * settle;
    const seconds = elapsed / 1000;
    const pose = {
      ...source,
      trunk: { ...source.trunk },
      headLean: { ...source.headLean },
      gaze: { ...source.gaze },
      left: { ...source.left },
      right: { ...source.right },
      action: activeAction.name,
      actionProgress: progress,
      actionElapsed: seconds,
      actionStrength: strength,
      rollAngle: 0,
    };

    // Interactive cursor/keyboard posture must not fight a scripted action.
    // Blend toward a neutral base first, then layer the action's coordinated pose.
    const idle = 1 - strength;
    pose.trunk.x *= idle;
    pose.trunk.y *= idle;
    pose.headLean.x *= idle;
    pose.headLean.y *= idle;
    pose.gaze.x *= idle;
    pose.gaze.y *= idle;
    pose.turn *= idle;
    pose.headYaw *= idle;
    pose.headPitch *= idle;
    pose.left.x = pose.left.x * idle + 209 * strength;
    pose.left.y = pose.left.y * idle + 322 * strength;
    pose.right.x = pose.right.x * idle + 250 * strength;
    pose.right.y = pose.right.y * idle + 323 * strength;

    switch (activeAction.name) {
      case "drink": {
        // A connected crouch: shoulders and head travel together so the neck
        // never appears detached from the torso.
        const sip = (1 + Math.sin(seconds * 5.6)) / 2;
        const crouch = strength * (0.92 + 0.08 * Math.sin(seconds * 2.1));
        // Move shoulders, torso and head as one connected chain; add repeated sipping dips.
        pose.trunk.x += 7 * crouch;
        pose.trunk.y += 58 * crouch;
        pose.headLean.x += 8 * crouch;
        pose.headLean.y += (75 + 7 * sip) * crouch;
        pose.headYaw += 0.035 * crouch;
        pose.headPitch += (0.14 + 0.045 * sip) * crouch;
        pose.left.x += 4 * crouch;
        pose.right.x -= 4 * crouch;
        pose.left.y += 11 * crouch;
        pose.right.y += 11 * crouch;
        pose.tail += Math.sin(seconds * 2.4) * 2.5 * strength;
        pose.closed = Math.max(pose.closed, pulse(seconds, 4.8) > 0.94 ? 0.35 : 0);
        break;
      }
      case "eat": {
        // Keep the neck anchored to the moving shoulders; add only a small
        // rhythmic nod at the muzzle rather than translating the head alone.
        const chew = Math.sin(seconds * 8.2);
        const crouch = strength * (0.94 + 0.06 * Math.sin(seconds * 1.7));
        const nibble = (3.5 + 3.5 * (1 + chew) / 2) * strength;
        pose.trunk.x += 5 * crouch;
        pose.trunk.y += 48 * crouch;
        pose.headLean.x += 6 * crouch;
        pose.headLean.y += 66 * crouch + nibble;
        pose.headYaw += 0.025 * crouch;
        pose.headPitch += 0.13 * crouch + chew * 0.035 * strength;
        pose.left.x += 3 * crouch;
        pose.right.x -= 3 * crouch;
        pose.left.y += 9 * crouch;
        pose.right.y += 9 * crouch;
        pose.tail += Math.sin(seconds * 5) * 3 * strength;
        break;
      }
      case "roll": {
        // One complete 360-degree body roll, followed by a brief recovery.
        // The renderer applies rollAngle to the cat body and both forelegs.
        const rollProgress = smooth(clamp((progress - 0.12) / 0.66));
        const tuck = Math.sin(Math.PI * rollProgress) * strength;
        pose.rollAngle = Math.PI * 2 * rollProgress;
        pose.trunk.x += Math.sin(rollProgress * Math.PI * 2) * 5 * strength;
        pose.trunk.y += 12 * strength;
        pose.headLean.x += 2 * strength;
        pose.headLean.y += 7 * strength;
        pose.headPitch -= 0.09 * strength;
        pose.left.x += 13 * tuck;
        pose.right.x -= 13 * tuck;
        pose.left.y -= 17 * strength;
        pose.right.y -= 17 * strength;
        pose.tail += Math.sin(rollProgress * Math.PI * 4) * 7 * strength;
        pose.earLeft += Math.sin(rollProgress * Math.PI * 2) * 3 * strength;
        pose.earRight -= Math.sin(rollProgress * Math.PI * 2) * 3 * strength;
        break;
      }
      case "cuddle": {
        // Keep the cat still; open the mouth for one short meow.
        const meowMouth = smooth((progress - 0.535) / 0.025) *
          (1 - smooth((progress - 0.69) / 0.055));
        pose.meowMouth = meowMouth * strength;
        break;
      }
      case "nap":
        pose.sleeping = true;
        pose.closed = 1;
        pose.headLean.y += 7 * strength;
        pose.headPitch += 0.035 * strength;
        pose.tail *= 0.45;
        break;
      case "stretch": {
        // Extend both forepaws upward/forward while arching the back slightly.
        const reach = Math.sin(Math.PI * clamp(progress / 0.78));
        pose.trunk.y -= 13 * reach;
        pose.trunk.x += Math.sin(seconds * 2) * 2 * reach;
        pose.headLean.y -= 8 * reach;
        pose.headPitch -= 0.075 * reach;
        pose.left.x -= 7 * reach;
        pose.left.y -= 18 * reach;
        pose.right.x += 7 * reach;
        pose.right.y -= 18 * reach;
        pose.tail += 10 * reach;
        break;
      }
      case "play": {
        // Keep the eyes calm, but let the shoulders, chest and head lean together
        // toward the yarn ball. The paw then reaches out from this shifted posture.
        pose.gaze.x = 0;
        pose.gaze.y = 0;
        pose.headYaw = 0;
        pose.headPitch = 0;
        pose.turn = 0;
        pose.headLean.x = 0;
        pose.headLean.y = 0;

        const { side, base, target } = getYarnPawTarget();
        const cycle = (seconds % 1.55) / 1.55;
        let reach = 0;
        if (cycle < 0.32) reach = smooth(cycle / 0.32);
        else if (cycle < 0.48) reach = 1;
        else if (cycle < 0.72) reach = 1 - 0.72 * smooth((cycle - 0.48) / 0.24);
        else if (cycle < 0.82) reach = 0.28 * (1 - smooth((cycle - 0.72) / 0.10));

        // Lean toward the ball's direction, with a small forward dip as the paw extends.
        // These torso values deform the upper body at the shoulders/chest while the
        // lower body stays relatively anchored; headLean keeps the neck connected.
        const bodyX = Math.max(-9, Math.min(9, (yarnBall.x - 300) * 0.075));
        const bodyY = Math.max(9, Math.min(18, 13 + (yarnBall.y - 326) * 0.06));
        const bodyEngagement = 0.62 + 0.38 * reach;
        pose.trunk.x += bodyX * bodyEngagement * strength;
        pose.trunk.y += bodyY * bodyEngagement * strength;
        pose.headLean.x += bodyX * 0.76 * bodyEngagement * strength;
        pose.headLean.y += bodyY * 0.78 * bodyEngagement * strength;
        pose.headPitch += 0.025 * bodyEngagement * strength;

        const paw = pose[side];
        paw.x = base.x + (target.x - base.x) * reach * strength;
        paw.y = base.y + (target.y - base.y) * reach * strength;
        pose.tail += 3.5 * Math.sin(seconds * 4.6) * strength;
        break;
      }
      default:
        break;
    }
    return pose;
  }

  function getMuzzleAnchor(pose) {
    // Match the original Canvas renderer's Sn() face transform.
    const gazeLift = (pose.gaze?.y ?? 0) * 0.55 + 6 * (pose.keyboardReady ?? 0);
    const yaw = pose.headYaw ?? 0;
    const pitch = pose.headPitch ?? 0;
    const headRotation = (pose.turn ?? 0) * 0.008 + (pose.headLean?.x ?? 0) * 0.00035;
    const localX = 26 * Math.sin(yaw);
    const localY = (gazeLift + 20) * Math.cos(pitch) + 26 * Math.cos(yaw) * Math.sin(pitch);
    const cosRotation = Math.cos(headRotation);
    const sinRotation = Math.sin(headRotation);
    return {
      x: 231 + (pose.headLean?.x ?? 0) + (pose.turn ?? 0) * 1.35 +
        localX * cosRotation - localY * sinRotation,
      y: 126 + (pose.headLean?.y ?? 0) + (pose.gaze?.y ?? 0) * 0.65 +
        (pose.breath ?? 0) + localX * sinRotation + localY * cosRotation,
    };
  }

  function drawCuddleMouth(ctx, pose) {
    const opening = clamp(pose.meowMouth ?? 0);
    if (opening < 0.025) return;
    const muzzle = getMuzzleAnchor(pose);
    ctx.save();
    ctx.translate(muzzle.x, muzzle.y + 4);
    ctx.rotate((pose.turn ?? 0) * 0.008 + (pose.headLean?.x ?? 0) * 0.00035);
    ctx.beginPath();
    ctx.ellipse(0, 1, 2.1 + opening * 2.5, 1.2 + opening * 4.1, 0, 0, Math.PI * 2);
    ctx.fillStyle = "#57434b";
    ctx.fill();
    if (opening > 0.32) {
      ctx.beginPath();
      ctx.ellipse(0, 4.2, 1.4 + opening * 0.7, 0.6 + opening * 1.15, 0, 0, Math.PI * 2);
      ctx.fillStyle = "#e58f9a";
      ctx.fill();
    }
    ctx.restore();
  }

  function drawBowl(ctx, x, y, kind, time, actionProgress = 0) {
    ctx.save();
    ctx.translate(x, y);
    ctx.scale(0.78, 0.78);
    ctx.globalAlpha = 0.98;
    ctx.fillStyle = "rgba(55, 44, 36, .13)";
    ctx.beginPath();
    ctx.ellipse(0, 14, 34, 6, 0, 0, Math.PI * 2);
    ctx.fill();

    const bowl = ctx.createLinearGradient(0, -5, 0, 22);
    bowl.addColorStop(0, kind === "water" ? "#dceceb" : "#f0c58e");
    bowl.addColorStop(1, kind === "water" ? "#8fb9ba" : "#d58c59");
    ctx.beginPath();
    ctx.moveTo(-31, -4);
    ctx.quadraticCurveTo(-25, 23, 0, 23);
    ctx.quadraticCurveTo(25, 23, 31, -4);
    ctx.closePath();
    ctx.fillStyle = bowl;
    ctx.fill();
    ctx.strokeStyle = kind === "water" ? "#66979d" : "#bf8050";
    ctx.lineWidth = 2;
    ctx.stroke();

    ctx.beginPath();
    ctx.ellipse(0, -4, 31, 8, 0, 0, Math.PI * 2);
    ctx.fillStyle = kind === "water" ? "#e2f0e8" : "#fff0cf";
    ctx.fill();
    ctx.strokeStyle = kind === "water" ? "#8fb9b6" : "#d39a68";
    ctx.stroke();

    if (kind === "water") {
      // Water is clipped to the inside of the bowl. The surface drops steadily
      // through the drinking action, leaving a visibly smaller pool over time.
      const remaining = 1 - smooth(clamp((actionProgress - 0.04) / 0.88));
      const surfaceY = -6 + (1 - remaining) * 16;
      if (remaining > 0.015) {
        ctx.save();
        ctx.beginPath();
        ctx.moveTo(-27, -2);
        ctx.quadraticCurveTo(-22, 18, 0, 18);
        ctx.quadraticCurveTo(22, 18, 27, -2);
        ctx.closePath();
        ctx.clip();
        const water = ctx.createLinearGradient(0, surfaceY, 0, 20);
        water.addColorStop(0, "#a9e2e5");
        water.addColorStop(1, "#4f9eae");
        ctx.fillStyle = water;
        ctx.fillRect(-29, surfaceY, 58, 22 - surfaceY);
        const wave = Math.sin(time * 5) * Math.min(1.4, remaining * 1.4);
        const surfaceWidth = 7 + remaining * 17;
        ctx.beginPath();
        ctx.ellipse(0, surfaceY, surfaceWidth, 2.2, 0, 0, Math.PI * 2);
        ctx.fillStyle = "#bcebef";
        ctx.fill();
        ctx.strokeStyle = "rgba(255,255,255,.78)";
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.ellipse(-4, surfaceY - 0.8, surfaceWidth * 0.42, 0.9, 0, 0, Math.PI * 2);
        ctx.stroke();
        ctx.restore();
      }
    } else {
      // Food is made of visible kibble pieces. Pieces disappear gradually as
      // the action advances, rather than leaving a full, static bowl throughout.
      const remaining = 1 - smooth(clamp((actionProgress - 0.04) / 0.88));
      const pieces = [
        [-15, -7], [-7, -11], [2, -9], [12, -7], [17, -1], [0, -2],
      ];
      const visibleCount = remaining <= 0.02 ? 0 : Math.ceil(pieces.length * remaining);
      const pieceScale = 0.62 + remaining * 0.38;
      for (let index = 0; index < visibleCount; index += 1) {
        const [px, py] = pieces[index];
        ctx.beginPath();
        ctx.ellipse(
          px + Math.sin(time * 3 + index) * 0.6,
          py,
          3.5 * pieceScale,
          2.5 * pieceScale,
          index * 0.5,
          0,
          Math.PI * 2,
        );
        ctx.fillStyle = ["#bb8452", "#e0aa69", "#a96d43"][index % 3];
        ctx.fill();
      }
    }
    ctx.restore();
  }

  function drawYarn(ctx) {
    const { x, y, rotation } = yarnBall;
    ctx.save();
    ctx.translate(x, y);
    ctx.rotate(rotation);
    ctx.strokeStyle = "#b9789d";
    ctx.lineWidth = 2.4;
    ctx.lineCap = "round";
    ctx.beginPath();
    ctx.moveTo(-7, 7);
    ctx.bezierCurveTo(-38, 20, -30, 42, -52, 40);
    ctx.stroke();
    const yarn = ctx.createRadialGradient(-5, -7, 2, 0, 0, 17);
    yarn.addColorStop(0, "#f6c5d8");
    yarn.addColorStop(1, "#c57ba1");
    ctx.beginPath();
    ctx.arc(0, 0, yarnBall.radius, 0, Math.PI * 2);
    ctx.fillStyle = yarn;
    ctx.fill();
    ctx.strokeStyle = "#a76289";
    ctx.lineWidth = 1.2;
    ctx.stroke();
    ctx.strokeStyle = "rgba(255,255,255,.78)";
    ctx.lineWidth = 2;
    for (let i = -1; i <= 1; i += 1) {
      ctx.beginPath();
      ctx.arc(i * 3, 0, 10 - Math.abs(i) * 2, -1.1, 1.25);
      ctx.stroke();
    }
    ctx.restore();
  }

  // Draw every add-on in the renderer's existing scene transform.
  // This keeps props and effects aligned with the original cat at every scale/DPR.
  const drawKeyboard = renderer.keyboard.bind(renderer);
  renderer.keyboard = (pose, settings, now, dpr) => {
    // The renderer has already applied its scene transform at this hook.
    sceneTransform = renderer.ctx.getTransform?.() ?? null;
    drawKeyboard(pose, settings, now, dpr);
    if (!pose.action) return;

    const seconds = pose.actionElapsed ?? 0;
    const definition = actionCatalog[pose.action];
    if (!definition) return;
    const ctx = renderer.ctx;
    ctx.save();

    // The renderer has already applied its own DPR, anchor and scale transforms.
    // Keep the label/effects in the same 564x480 scene coordinate system as the cat.
    const tagX = 357;
    const tagY = 76;
    ctx.shadowColor = "rgba(63, 78, 60, .14)";
    ctx.shadowBlur = 12;
    ctx.shadowOffsetY = 3;
    ctx.beginPath();
    ctx.roundRect(tagX - 3, tagY - 16, 112, 29, 14);
    ctx.fillStyle = "rgba(255, 250, 235, .9)";
    ctx.fill();
    ctx.shadowColor = "transparent";
    ctx.strokeStyle = "rgba(161, 177, 142, .62)";
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.fillStyle = "#78916d";
    ctx.font = "600 11px -apple-system, BlinkMacSystemFont, sans-serif";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(definition.status, tagX + 53, tagY - 1);

    if (pose.action === "cuddle") {
      const rise = (seconds * 18) % 22;
      drawHeart(ctx, 291 + Math.sin(seconds * 2) * 5, 80 - rise, 8, 0.82);
      drawHeart(ctx, 316 + Math.sin(seconds * 1.7 + 1) * 4, 105 - rise * 0.7, 5.5, 0.7);
    } else if (pose.action === "roll") {
      for (let i = 0; i < 4; i += 1) {
        const angle = seconds * 5 + i * Math.PI / 2;
        const x = 231 + Math.cos(angle) * 87;
        const y = 242 + Math.sin(angle) * 95;
        drawSparkle(ctx, x, y, 4 + pulse(seconds + i) * 2, 0.8);
      }
    } else if (pose.action === "stretch") {
      for (let i = 0; i < 5; i += 1) {
        const x = 184 + i * 23;
        ctx.strokeStyle = `rgba(225, 177, 108, ${0.38 + pulse(seconds + i) * 0.32})`;
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.moveTo(x, 64 + Math.sin(seconds * 2 + i) * 3);
        ctx.lineTo(x + (i - 2) * 2, 54 + Math.sin(seconds * 2 + i) * 3);
        ctx.stroke();
      }
    } else if (pose.action === "nap") {
      drawMoon(ctx, 308, 69, 10);
    } else if (pose.action === "play") {
      drawSparkle(ctx, 350, 245 + Math.sin(seconds * 4) * 4, 4, 0.8);
    }
    ctx.restore();
  };

  // Inject the action pose before the original renderer paints the cat.
  // The renderer then draws the cat, keyboard, props and effects in one coordinate space.
  const drawFrame = renderer.draw.bind(renderer);
  renderer.draw = (sourcePose, settings, now, handover) => {
    // model.update already returned the fully composed action pose.
    const pose = sourcePose;
    if (pose?.action) {
      diagnostics.lastDrawAction = pose.action;
      diagnostics.lastActionDrawPose = {
        action: pose.action,
        actionElapsed: pose.actionElapsed,
        actionStrength: pose.actionStrength,
        headLean: pose.headLean ? { ...pose.headLean } : null,
        trunk: pose.trunk ? { ...pose.trunk } : null,
        left: pose.left ? { x: pose.left.x, y: pose.left.y } : null,
        right: pose.right ? { x: pose.right.x, y: pose.right.y } : null,
        headYaw: pose.headYaw,
        headPitch: pose.headPitch,
      };
      if (diagnosticEvents.filter((event) => event.type === "action-pose-received-by-renderer").length === 0) {
        recordDiagnostic("action-pose-received-by-renderer", diagnostics.lastActionDrawPose);
      }
    }
    sceneTransform = null;
    try {
      drawFrame(pose, settings, now, handover);
      diagnostics.draws += 1;
      if (diagnostics.draws === 1) recordDiagnostic("renderer-draw-first");
    } catch (error) {
      diagnostics.lastError = String(error?.stack || error);
      recordDiagnostic("renderer-error", { error: diagnostics.lastError });
      diagnostics.status = "draw-error";
      publishDiagnostics();
      throw error;
    }

    // The original model's pose.active only tracks its own mouse/keyboard
    // interactions. It does not know about extension actions, so explicitly
    // keep requesting frames until the active action expires.
    if (activeAction) bridge.requestFrame?.();

    // Props are foreground objects. Draw them after the cat, keyboard and paws,
    // using the exact transform captured inside the original renderer pipeline.
    if (diagnostics.draws % 10 === 0) publishDiagnostics();
    if (!pose.action || !sceneTransform) return;
    const ctx = renderer.ctx;
    ctx.save();
    ctx.setTransform(
      sceneTransform.a, sceneTransform.b, sceneTransform.c,
      sceneTransform.d, sceneTransform.e, sceneTransform.f,
    );
    const seconds = pose.actionElapsed ?? 0;
    if (pose.action === "drink" || pose.action === "eat") {
      const muzzle = getMuzzleAnchor(pose);
      const kind = pose.action === "drink" ? "water" : "food";
      // Fix the bowl at the pose's intended contact point. It must NOT follow
      // the moving head, otherwise the cat can never visibly reach the food.
      const targetPose = {
        ...pose,
        headLean: kind === "water" ? { x: 8, y: 78.5 } : { x: 6, y: 71.25 },
        headYaw: kind === "water" ? 0.035 : 0.025,
        headPitch: kind === "water" ? 0.1625 : 0.13,
        gaze: { x: 0, y: 0 },
        turn: 0,
        breath: 0,
        keyboardReady: 0,
      };
      const targetMuzzle = getMuzzleAnchor(targetPose);
      const surfaceOffset = kind === "water" ? 4 * 0.78 : 10 * 0.78;
      const bowl = { x: targetMuzzle.x, y: targetMuzzle.y + surfaceOffset + 16 };
      diagnostics.lastTargetAlignment = {
        action: pose.action,
        muzzle: { x: Number(muzzle.x.toFixed(2)), y: Number(muzzle.y.toFixed(2)) },
        targetMuzzle: { x: Number(targetMuzzle.x.toFixed(2)), y: Number(targetMuzzle.y.toFixed(2)) },
        bowl: { x: Number(bowl.x.toFixed(2)), y: Number(bowl.y.toFixed(2)) },
        targetSurfaceY: Number((bowl.y - surfaceOffset - 16).toFixed(2)),
        verticalGap: Number((muzzle.y - targetMuzzle.y).toFixed(2)),
        bowlLowering: 16,
        bowlHeldBy: "none",
      };
      if (window.__copyCatActionDiagnostics) {
        window.__copyCatActionDiagnostics.lastTargetAlignment = diagnostics.lastTargetAlignment;
      }
      const actionProgress = clamp(pose.actionProgress ?? 0);
      const remaining = 1 - smooth(clamp((actionProgress - 0.04) / 0.88));
      if (kind === "water") {
        diagnostics.lastWaterLevel = Number(remaining.toFixed(3));
        diagnostics.lastWaterProgress = Number(actionProgress.toFixed(3));
        if (window.__copyCatActionDiagnostics) {
          window.__copyCatActionDiagnostics.lastWaterLevel = diagnostics.lastWaterLevel;
          window.__copyCatActionDiagnostics.lastWaterProgress = diagnostics.lastWaterProgress;
        }
      } else {
        diagnostics.lastFoodLevel = Number(remaining.toFixed(3));
        diagnostics.lastFoodPieces = remaining <= 0.02 ? 0 : Math.ceil(6 * remaining);
        if (window.__copyCatActionDiagnostics) {
          window.__copyCatActionDiagnostics.lastFoodLevel = diagnostics.lastFoodLevel;
          window.__copyCatActionDiagnostics.lastFoodPieces = diagnostics.lastFoodPieces;
        }
      }
      drawBowl(ctx, bowl.x, bowl.y, kind, seconds, actionProgress);
    }
    if (pose.action === "play") drawYarn(ctx);
    if (pose.action === "cuddle") drawCuddleMouth(ctx, pose);
    ctx.restore();
  };

  function drawHeart(ctx, x, y, size, alpha) {
    ctx.save();
    ctx.globalAlpha = alpha;
    ctx.translate(x, y);
    ctx.scale(size / 10, size / 10);
    ctx.beginPath();
    ctx.moveTo(0, 8);
    ctx.bezierCurveTo(-15, -1, -9, -12, 0, -5);
    ctx.bezierCurveTo(9, -12, 15, -1, 0, 8);
    ctx.fillStyle = "#e99aa4";
    ctx.fill();
    ctx.restore();
  }

  function drawSparkle(ctx, x, y, size, alpha) {
    ctx.save();
    ctx.globalAlpha = alpha;
    ctx.translate(x, y);
    ctx.strokeStyle = "#e5b86d";
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.moveTo(0, -size);
    ctx.quadraticCurveTo(1, -1, size, 0);
    ctx.quadraticCurveTo(1, 1, 0, size);
    ctx.quadraticCurveTo(-1, 1, -size, 0);
    ctx.quadraticCurveTo(-1, -1, 0, -size);
    ctx.stroke();
    ctx.restore();
  }

  function drawMoon(ctx, x, y, size) {
    ctx.save();
    ctx.beginPath();
    ctx.moveTo(x + size * 0.25, y - size);
    ctx.bezierCurveTo(x - size * 1.2, y - size * 0.8, x - size * 1.2, y + size * 0.8, x + size * 0.25, y + size);
    ctx.bezierCurveTo(x - size * 0.15, y + size * 0.22, x - size * 0.15, y - size * 0.22, x + size * 0.25, y - size);
    ctx.closePath();
    ctx.fillStyle = "#e9c77d";
    ctx.fill();
    ctx.restore();
  }

  window.addEventListener("copycat-action", (event) => startAction(event.detail));
  window.addEventListener("error", (event) => { diagnostics.lastError = String(event.message || event.error || "window error"); recordDiagnostic("window-error", { error: diagnostics.lastError }); publishDiagnostics(); });
  window.addEventListener("unhandledrejection", (event) => { diagnostics.lastError = String(event.reason?.stack || event.reason || "unhandled rejection"); recordDiagnostic("unhandled-rejection", { error: diagnostics.lastError }); publishDiagnostics(); });
  if (typeof document !== "undefined") {
    // The preview UI is assembled dynamically; delegation also handles buttons added later.
    document.addEventListener("click", (event) => {
      const button = event.target?.closest?.("[data-cat-action]");
      if (button?.dataset?.catAction) {
        startAction(button.dataset.catAction);
        publishDiagnostics();
      }
    });
  }
  window.__copyCatActions = {
    start: startAction,
    stop: () => startAction("idle"),
    get active() {
      return activeAction ? { ...activeAction } : null;
    },
    get yarnBall() {
      return { ...yarnBall };
    },
  };
  window.__copyCatActionStatus = "ready";
  diagnostics.status = "ready";
  publishDiagnostics();
  return true;
  }
  return false;
}

// The app bundle and this extension are separate module scripts. Do not assume
// the renderer bridge exists when this module first evaluates: wait for the
// app to finish constructing its model and renderer, then install exactly once.
window.__copyCatActionStatus = "waiting-for-renderer";
let bridgeWaitAttempts = 0;
function waitForCatActionBridge() {
  if (installCatActions(window.__copyCatActionBridge)) return;
  bridgeWaitAttempts += 1;
  if (bridgeWaitAttempts >= 400) {
    window.__copyCatActionStatus = "renderer-bridge-timeout";
    console.error("[CopyCat] Action extension could not find the renderer bridge.");
    return;
  }
  window.setTimeout(waitForCatActionBridge, 25);
}
waitForCatActionBridge();
