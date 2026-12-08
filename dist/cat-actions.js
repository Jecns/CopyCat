/**
 * CopyCat · 原角色动作扩展
 *
 * The original cat is still rendered by the existing Canvas engine. This module
 * only drives its pose and adds small, hand-drawn props/effects around it.
 */
const bridge = window.__copyCatActionBridge;

if (bridge?.model && bridge?.renderer) {
  const { model, renderer } = bridge;
  const actionCatalog = {
    drink: { label: "喝水", status: "正在喝水", duration: 7600 },
    eat: { label: "吃东西", status: "正在吃东西", duration: 7200 },
    roll: { label: "打滚", status: "开心打滚", duration: 6800 },
    cuddle: { label: "撒娇", status: "正在撒娇", duration: 6500 },
    nap: { label: "打瞌睡", status: "睡得香香", duration: 10000 },
    stretch: { label: "伸懒腰", status: "伸个懒腰", duration: 5600 },
    play: { label: "玩毛线球", status: "追毛线球", duration: 9000 },
  };

  let activeAction = null;
  const clamp = (value, min = 0, max = 1) => Math.max(min, Math.min(max, value));
  const smooth = (value) => {
    const t = clamp(value);
    return t * t * (3 - 2 * t);
  };
  const pulse = (time, speed = 1) => (Math.sin(time * speed) + 1) / 2;

  function startAction(name) {
    if (name === "idle") {
      activeAction = null;
      bridge.requestFrame?.();
      return;
    }
    const definition = actionCatalog[name];
    if (!definition) return;
    const startedAt = Date.now();
    activeAction = { name, startedAt, duration: definition.duration };
    model.lastAction = startedAt;
    model.pose.active = true;
    model.pose.sleeping = false;
    bridge.requestFrame?.();
  }

  // Keep the app's 60fps animation loop awake only while an interaction is active.
  const updateModel = model.update.bind(model);
  model.update = (delta, now = Date.now()) => {
    const pose = updateModel(delta, now);
    if (activeAction) {
      if (now - activeAction.startedAt >= activeAction.duration) {
        activeAction = null;
      } else {
        pose.active = true;
      }
    }
    return pose;
  };

  function makeActionPose(source, now) {
    if (!activeAction) return source;
    const elapsed = Math.max(0, now - activeAction.startedAt);
    const progress = clamp(elapsed / activeAction.duration);
    const approach = smooth(progress / 0.2);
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

    switch (activeAction.name) {
      case "drink":
        pose.headLean.x += 43 * strength;
        pose.headLean.y += 60 * strength;
        pose.headYaw += 0.11 * strength;
        pose.headPitch += 0.18 * strength;
        pose.trunk.y += 4 * strength;
        pose.closed = Math.max(pose.closed, pulse(seconds, 4.8) > 0.94 ? 0.45 : 0);
        break;
      case "eat":
        pose.headLean.x += 38 * strength;
        pose.headLean.y += 53 * strength + Math.sin(seconds * 8) * 2.2 * strength;
        pose.headPitch += 0.2 * strength;
        pose.trunk.y += 5 * strength;
        pose.tail += Math.sin(seconds * 5) * 2.5 * strength;
        break;
      case "roll":
        pose.rollAngle = progress * Math.PI * 2;
        pose.breath += Math.sin(seconds * 7) * 2.5;
        pose.tail += Math.sin(seconds * 9) * 6;
        break;
      case "cuddle":
        pose.headLean.x += Math.sin(seconds * 2.8) * 9 * strength - 5 * strength;
        pose.headLean.y -= 9 * strength;
        pose.headYaw += Math.sin(seconds * 2.1) * 0.07 * strength;
        pose.closed = Math.max(pose.closed, 0.18 + pulse(seconds, 2.5) * 0.18 * strength);
        pose.petting = Math.max(pose.petting, 0.72 * strength);
        pose.earLeft -= 2.5 * strength;
        pose.earRight += 2.5 * strength;
        break;
      case "nap":
        pose.sleeping = true;
        pose.closed = 1;
        pose.headLean.y += 7 * strength;
        pose.headPitch += 0.035 * strength;
        pose.tail *= 0.45;
        break;
      case "stretch": {
        const reach = Math.sin(Math.PI * clamp(progress / 0.78));
        pose.trunk.y -= 7 * reach;
        pose.headLean.y -= 5 * reach;
        pose.headPitch -= 0.05 * reach;
        pose.left.x -= 10 * reach;
        pose.left.y += 11 * reach;
        pose.right.x += 10 * reach;
        pose.right.y += 11 * reach;
        pose.tail += 7 * reach;
        break;
      }
      case "play":
        pose.headLean.x += 11 * Math.sin(seconds * 3.6) * strength;
        pose.headLean.y += 5 * Math.sin(seconds * 5.2) * strength;
        pose.gaze.x += 16 * Math.sin(seconds * 3.2) * strength;
        pose.gaze.y += 7 * Math.cos(seconds * 3.2) * strength;
        pose.headYaw += 0.09 * Math.sin(seconds * 3.2) * strength;
        pose.left.x += 9 * Math.max(0, Math.sin(seconds * 4.8)) * strength;
        pose.left.y -= 5 * Math.max(0, Math.sin(seconds * 4.8)) * strength;
        pose.tail += 7 * Math.sin(seconds * 5) * strength;
        break;
      default:
        break;
    }
    return pose;
  }

  function drawBowl(ctx, x, y, kind, time) {
    ctx.save();
    ctx.translate(x, y);
    ctx.globalAlpha = 0.98;
    ctx.fillStyle = "rgba(55, 44, 36, .13)";
    ctx.beginPath();
    ctx.ellipse(0, 14, 34, 6, 0, 0, Math.PI * 2);
    ctx.fill();

    const bowl = ctx.createLinearGradient(0, -5, 0, 22);
    bowl.addColorStop(0, kind === "water" ? "#b8d8d7" : "#f0c58e");
    bowl.addColorStop(1, kind === "water" ? "#78a8ad" : "#d58c59");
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
      const wave = Math.sin(time * 5) * 2;
      ctx.beginPath();
      ctx.ellipse(0, -4, 21 + wave, 4.2, 0, 0, Math.PI * 2);
      ctx.fillStyle = "#91c8ca";
      ctx.fill();
      ctx.strokeStyle = "rgba(255,255,255,.72)";
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.ellipse(-5, -5, 9 + wave * 0.3, 1.8, 0, 0, Math.PI * 2);
      ctx.stroke();
      for (let i = 0; i < 2; i += 1) {
        const t = (time * 1.8 + i * 0.5) % 1;
        ctx.globalAlpha = 0.55 * (1 - t);
        ctx.fillStyle = "#f7ffff";
        ctx.beginPath();
        ctx.arc(13 + i * 4, -11 - t * 12, 1.8, 0, Math.PI * 2);
        ctx.fill();
      }
    } else {
      const pieces = [[-13, -7], [-3, -10], [8, -7], [15, -3], [1, -2]];
      pieces.forEach(([px, py], index) => {
        ctx.beginPath();
        ctx.ellipse(px + Math.sin(time * 3 + index) * 1.2, py, 3.2, 2.3, index * 0.5, 0, Math.PI * 2);
        ctx.fillStyle = ["#bb8452", "#e0aa69", "#a96d43"][index % 3];
        ctx.fill();
      });
      ctx.fillStyle = "#fff2d8";
      ctx.font = "10px sans-serif";
      ctx.textAlign = "center";
      ctx.fillText("🐟", 0, -18);
    }
    ctx.restore();
  }

  function drawYarn(ctx, time) {
    const x = 326 + Math.sin(time * 2.6) * 7;
    const y = 267 + Math.cos(time * 3.2) * 4;
    ctx.save();
    ctx.strokeStyle = "#b9789d";
    ctx.lineWidth = 2.4;
    ctx.lineCap = "round";
    ctx.beginPath();
    ctx.moveTo(x - 7, y + 7);
    ctx.bezierCurveTo(x - 38, y + 20, x - 30, y + 42, x - 52, y + 40);
    ctx.stroke();
    const yarn = ctx.createRadialGradient(x - 5, y - 7, 2, x, y, 17);
    yarn.addColorStop(0, "#f6c5d8");
    yarn.addColorStop(1, "#c57ba1");
    ctx.beginPath();
    ctx.arc(x, y, 15, 0, Math.PI * 2);
    ctx.fillStyle = yarn;
    ctx.fill();
    ctx.strokeStyle = "#a76289";
    ctx.lineWidth = 1.2;
    ctx.stroke();
    ctx.strokeStyle = "rgba(255,255,255,.78)";
    ctx.lineWidth = 2;
    for (let i = -1; i <= 1; i += 1) {
      ctx.beginPath();
      ctx.arc(x + i * 3, y, 10 - Math.abs(i) * 2, -1.1, 1.25);
      ctx.stroke();
    }
    ctx.restore();
  }

  function drawProps(ctx, pose, now, scale) {
    const seconds = pose.actionElapsed ?? 0;
    if (pose.action === "drink") drawBowl(ctx, 286, 235, "water", seconds);
    if (pose.action === "eat") drawBowl(ctx, 286, 235, "food", seconds);
    if (pose.action === "play") drawYarn(ctx, seconds);
  }

  function withStageTransform(ctx, canvas, settings, draw) {
    const ratio = canvas.width / 564;
    ctx.save();
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.translate(230, 405);
    ctx.scale((settings.scale ?? 1) * 0.84, (settings.scale ?? 1) * 0.84);
    ctx.translate(-230, -405);
    draw();
    ctx.restore();
  }

  const drawKeyboard = renderer.keyboard.bind(renderer);
  renderer.keyboard = (pose, settings, now, dpr) => {
    drawKeyboard(pose, settings, now, dpr);
    if (pose.action === "drink" || pose.action === "eat" || pose.action === "play") {
      drawProps(renderer.ctx, pose, now, settings.scale);
    }
  };

  const drawFrame = renderer.draw.bind(renderer);
  renderer.draw = (sourcePose, settings, now, handover) => {
    const pose = makeActionPose(sourcePose, now);
    drawFrame(pose, settings, now, handover);
    if (!activeAction || handover) return;

    const definition = actionCatalog[activeAction.name];
    const seconds = pose.actionElapsed ?? 0;
    withStageTransform(renderer.ctx, renderer.canvas, settings, () => {
      const ctx = renderer.ctx;
      // A quiet, warm status tag: it never covers the cat's face or the keyboard.
      const tagX = 357;
      const tagY = 76;
      ctx.save();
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
      ctx.restore();

      if (activeAction.name === "cuddle") {
        const rise = (seconds * 18) % 22;
        drawHeart(ctx, 291 + Math.sin(seconds * 2) * 5, 80 - rise, 8, 0.82);
        drawHeart(ctx, 316 + Math.sin(seconds * 1.7 + 1) * 4, 105 - rise * 0.7, 5.5, 0.7);
      } else if (activeAction.name === "roll") {
        for (let i = 0; i < 4; i += 1) {
          const angle = seconds * 5 + i * Math.PI / 2;
          const x = 231 + Math.cos(angle) * 87;
          const y = 242 + Math.sin(angle) * 95;
          drawSparkle(ctx, x, y, 4 + pulse(seconds + i) * 2, 0.8);
        }
      } else if (activeAction.name === "stretch") {
        for (let i = 0; i < 5; i += 1) {
          const x = 184 + i * 23;
          ctx.strokeStyle = `rgba(225, 177, 108, ${0.38 + pulse(seconds + i) * 0.32})`;
          ctx.lineWidth = 2;
          ctx.beginPath();
          ctx.moveTo(x, 64 + Math.sin(seconds * 2 + i) * 3);
          ctx.lineTo(x + (i - 2) * 2, 54 + Math.sin(seconds * 2 + i) * 3);
          ctx.stroke();
        }
      } else if (activeAction.name === "nap") {
        drawMoon(ctx, 308, 69, 10);
      } else if (activeAction.name === "play") {
        drawSparkle(ctx, 350, 245 + Math.sin(seconds * 4) * 4, 4, 0.8);
      }
    });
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
  if (typeof document !== "undefined") {
    document.querySelectorAll("[data-cat-action]").forEach((button) => {
      button.addEventListener("click", () => startAction(button.dataset.catAction));
    });
  }
  window.__copyCatActions = {
    start: startAction,
    stop: () => startAction("idle"),
    get active() {
      return activeAction ? { ...activeAction } : null;
    },
  };
}
