const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const assert = require('node:assert/strict');

const listeners = new Map();
const documentListeners = new Map();
const scheduledCallbacks = [];
const document = {
  addEventListener(name, callback) { documentListeners.set(name, callback); },
  dispatchEvent(event) { documentListeners.get(event.type)?.(event); },
};
const window = {
  __copyCatActionBridge: null,
  addEventListener(name, callback) {
    listeners.set(name, callback);
  },
  dispatchEvent(event) {
    listeners.get(event.type)?.(event);
  },
  setTimeout(callback) {
    scheduledCallbacks.push(callback);
    return scheduledCallbacks.length;
  },
};

class CustomEvent {
  constructor(type, init = {}) {
    this.type = type;
    this.detail = init.detail;
  }
}

const playedAudio = [];
class AudioMock {
  constructor(url) {
    this.src = url;
    this.preload = "";
    this.volume = 1;
    this.currentTime = 0;
    this.paused = true;
    playedAudio.push(this);
  }
  pause() { this.paused = true; }
  play() {
    this.paused = false;
    this.playCount = (this.playCount || 0) + 1;
    return Promise.resolve();
  }
}

const drawCalls = [];
const gradient = { addColorStop() {} };
const context = new Proxy({}, {
  get(target, key) {
    if (key === 'createLinearGradient' || key === 'createRadialGradient') {
      return () => gradient;
    }
    if (key === 'measureText') return () => ({ width: 20 });
    if (key === 'getTransform') return () => ({ a: 1.2, b: 0, c: 0, d: 1.2, e: 12, f: 18 });
    if (key in target) return target[key];
    return (...args) => drawCalls.push([String(key), ...args]);
  },
  set(target, key, value) {
    target[key] = value;
    return true;
  },
});

const model = {
  lastAction: Date.now(),
  pose: {
    active: false,
    sleeping: false,
    closed: 0,
    trunk: { x: 0, y: 0 },
    headLean: { x: 0, y: 0 },
    gaze: { x: 0, y: 0 },
    left: { x: 209, y: 322 },
    right: { x: 250, y: 323 },
    headYaw: 0,
    headPitch: 0,
    turn: 0,
    keyboardReady: 0,
    tail: 0,
    breath: 0,
    petting: 0,
    earLeft: 0,
    earRight: 0,
  },
  receive(frame) { this.lastReceivedFrame = frame; this.receiveCount = (this.receiveCount || 0) + 1; },
  update() {
    this.pose.active = false;
    // Match the real application model: update mutates pose and returns undefined.
  },
};

const renderedActions = [];
const renderer = {
  ctx: context,
  canvas: {
    width: 1128,
    height: 960,
    style: { cursor: "" },
    getBoundingClientRect() { return { left: 0, top: 0, width: 564, height: 480 }; },
  },
  keyboard() {},
  draw(pose, settings, now) {
    renderedActions.push(pose.action ?? null);
    this.keyboard(pose, settings, now, 2);
  },
};

let requestedFrames = 0;
const source = fs.readFileSync(
  path.join(__dirname, '..', 'frontend', 'cat-actions-v14.js'),
  'utf8',
);
vm.runInNewContext(source, {
  window,
  CustomEvent,
  Audio: AudioMock,
  Date,
  Math,
  console,
  document,
}, { filename: 'cat-actions.js' });

// Simulate the app module finishing after the extension module evaluates.
// The extension must wait for the bridge instead of silently remaining inert.
assert.equal(window.__copyCatActionStatus, 'waiting-for-renderer');
window.__copyCatActionBridge = {
  model,
  renderer,
  requestFrame() {
    requestedFrames += 1;
  },
};
assert.equal(scheduledCallbacks.length, 1, 'extension should retry while renderer is unavailable');
scheduledCallbacks.shift()();
assert.equal(window.__copyCatActionStatus, 'ready', 'extension should install when renderer bridge appears');

const actions = ['drink', 'eat', 'roll', 'cuddle', 'nap', 'stretch', 'play'];

// Verify real button clicks, including controls rendered dynamically after module startup.
for (const action of ['drink', 'eat']) {
  const button = { dataset: { catAction: action } };
  document.dispatchEvent({ type: 'click', target: { closest: (selector) => selector === '[data-cat-action]' ? button : null } });
  assert.equal(window.__copyCatActions.active.name, action, `${action} button click should start the action`);
}
for (const action of actions) {
  window.dispatchEvent(new CustomEvent('copycat-action', { detail: action }));
  if (action === 'drink' || action === 'eat' || action === 'play') {
    const receiveCountBefore = model.receiveCount || 0;
    model.receive({ seq: 100 + receiveCountBefore, cursor: { x: 300, y: 180 }, keys: [], buttons: [], pulses: [], permissions: {} });
    assert.equal(model.receiveCount || 0, receiveCountBefore,
      `${action} should freeze host input frames and virtual cursor movement during the action`);
    const pointerEvent = { type: 'pointermove', cancelable: true, prevented: false, stopped: false, preventDefault() { this.prevented = true; }, stopImmediatePropagation() { this.stopped = true; } };
    window.dispatchEvent(pointerEvent);
    assert.equal(pointerEvent.prevented, true, `${action} should suppress pointer movement during the action`);
    assert.equal(pointerEvent.stopped, true, `${action} should prevent pointer handlers from reaching the cat`);
    const keyEvent = { type: 'keydown', cancelable: true, prevented: false, stopped: false, preventDefault() { this.prevented = true; }, stopImmediatePropagation() { this.stopped = true; } };
    window.dispatchEvent(keyEvent);
    assert.equal(keyEvent.stopped, true, `${action} should suppress keyboard input during the action`);
  }
  const now = Date.now() + 300;
  const pose = model.update(1 / 60, now);
  assert.ok(pose, `${action} should produce a composed pose from model.pose`);
  assert.equal(model.pose.active, true, `${action} must keep the base animation loop active`);
  const drawStart = drawCalls.length;
  renderer.draw(pose, { scale: 1 }, now);
  if (action === 'drink' || action === 'eat') {
    const alignment = window.__copyCatActionDiagnostics?.lastTargetAlignment;
    assert.ok(alignment, `${action} should calculate a muzzle-to-bowl target`);
    assert.equal(alignment.action, action);
    assert.equal(alignment.bowlLowering, 16, `${action} bowl should sit slightly lower`);
    assert.equal(alignment.bowlHeldBy, 'none', `${action} bowl should not have a hand attached`);
    assert.ok(drawCalls.slice(drawStart).some(([name]) => name === 'ellipse'), `${action} should draw the bowl surface`);
    assert.ok(Math.abs(alignment.targetSurfaceY - alignment.targetMuzzle.y) < 0.01,
      `${action} bowl surface should be placed at the intended contact point: ${JSON.stringify(alignment)}`);
    if (action === 'drink') {
      const startedAt = window.__copyCatActions.active.startedAt;
      const earlyPose = model.update(1 / 60, startedAt + 900);
      renderer.draw(earlyPose, { scale: 1 }, startedAt + 900);
      const earlyWater = window.__copyCatActionDiagnostics.lastWaterLevel;
      const laterPose = model.update(1 / 60, startedAt + 5600);
      renderer.draw(laterPose, { scale: 1 }, startedAt + 5600);
      const laterWater = window.__copyCatActionDiagnostics.lastWaterLevel;
      assert.ok(earlyWater > laterWater, `water level should decrease as the cat drinks: early=${earlyWater}, later=${laterWater}`);
      assert.ok(laterWater < 0.5, `water should be visibly lower near the end of drinking: ${laterWater}`);
    }
    if (action === 'eat') {
      const startedAt = window.__copyCatActions.active.startedAt;
      const earlyPose = model.update(1 / 60, startedAt + 900);
      renderer.draw(earlyPose, { scale: 1 }, startedAt + 900);
      const earlyFood = window.__copyCatActionDiagnostics.lastFoodPieces;
      const laterPose = model.update(1 / 60, startedAt + 5600);
      renderer.draw(laterPose, { scale: 1 }, startedAt + 5600);
      const laterFood = window.__copyCatActionDiagnostics.lastFoodPieces;
      assert.ok(earlyFood > laterFood, `food pieces should decrease as the cat eats: early=${earlyFood}, later=${laterFood}`);
      assert.ok(laterFood < 3, `food should be visibly reduced near the end of eating: ${laterFood}`);
    }
    assert.ok(drawCalls.slice(drawStart).some(([name, x, y]) =>
      name === 'translate' && Math.abs(x - alignment.bowl.x) < 0.01 && Math.abs(y - alignment.bowl.y) < 0.01),
    `${action} bowl should be drawn at its calculated muzzle target: ${JSON.stringify(drawCalls.slice(drawStart).filter(([name]) => name === 'translate'))}`);
  }
  assert.equal(pose.active, true, `${action} should keep the animation loop alive`);
  assert.equal(renderedActions.at(-1), action, `${action} should reach the renderer`);
  assert.equal(window.__copyCatActions.active.name, action);
  if (action === 'roll') {
    const startedAt = window.__copyCatActions.active.startedAt;
    const midRoll = model.update(1 / 60, startedAt + 0.48 * window.__copyCatActions.active.duration);
    assert.ok(midRoll.rollAngle > Math.PI,
      `roll should rotate beyond a half-turn, not just rock side-to-side: angle=${midRoll.rollAngle}`);
    const endRoll = model.update(1 / 60, startedAt + 0.8 * window.__copyCatActions.active.duration);
    assert.ok(endRoll.rollAngle > Math.PI * 1.9,
      `roll should complete a near-full rotation before recovery: angle=${endRoll.rollAngle}`);
  }
  if (action === 'play') {
    const startedAt = window.__copyCatActions.active.startedAt;
    const yarnBefore = window.__copyCatActions.yarnBall;
    const reachPose = model.update(1 / 60, startedAt + 2100);
    assert.equal(reachPose.headYaw, 0, 'playing with yarn must not swing the cat head');
    assert.equal(reachPose.gaze.x, 0, 'playing with yarn must keep horizontal gaze stable');
    assert.equal(reachPose.gaze.y, 0, 'playing with yarn must keep vertical gaze stable');
    assert.ok(reachPose.trunk.y > 8,
      'the upper torso should lean forward with the paw instead of staying frozen');
    assert.ok(reachPose.trunk.x > 0,
      'the torso should shift horizontally toward the default yarn-ball position');
    assert.ok(reachPose.headLean.y > 5,
      'the head should follow the chest so the neck remains connected');
    assert.ok(reachPose.right.x > 250 || reachPose.left.x > 209,
      'the nearer forepaw should extend toward the yarn ball');

    const pointerDown = {
      type: 'pointerdown', button: 0, pointerId: 7, clientX: 216, clientY: 204.6,
      cancelable: true, preventDefault() { this.prevented = true; },
      stopImmediatePropagation() { this.stopped = true; },
    };
    window.dispatchEvent(pointerDown);
    assert.equal(window.__copyCatActions.yarnBall.dragging, true,
      'pressing the yarn ball should begin a drag');
    const pointerMove = {
      type: 'pointermove', pointerId: 7, clientX: 204, clientY: 189,
      cancelable: true, preventDefault() { this.prevented = true; },
      stopImmediatePropagation() { this.stopped = true; },
    };
    window.dispatchEvent(pointerMove);
    const yarnAfter = window.__copyCatActions.yarnBall;
    assert.ok(yarnAfter.x < yarnBefore.x && yarnAfter.y < yarnBefore.y,
      'dragging the yarn ball should update its scene position');
    const followPose = model.update(1 / 60, startedAt + 2200);
    assert.ok(followPose.trunk.x < reachPose.trunk.x,
      'the upper torso should shift with the ball when the user drags it left');
    assert.ok(followPose.trunk.y < reachPose.trunk.y,
      'the upper torso should adjust its forward lean when the user drags the ball upward');
    const pointerUp = {
      type: 'pointerup', pointerId: 7, clientX: 204, clientY: 189,
      cancelable: true, preventDefault() { this.prevented = true; },
      stopImmediatePropagation() { this.stopped = true; },
    };
    window.dispatchEvent(pointerUp);
    assert.equal(window.__copyCatActions.yarnBall.dragging, false,
      'releasing the mouse should release the yarn ball');
  }
  if (action === 'cuddle') {
    const startedAt = window.__copyCatActions.active.startedAt;
    const duration = window.__copyCatActions.active.duration;
    const stillPose = model.update(1 / 60, startedAt + 0.33 * duration);
    assert.equal(stillPose.meowMouth || 0, 0, 'cuddle should stay quiet before the meow');
    const meowPose = model.update(1 / 60, startedAt + 0.58 * duration);
    assert.ok(meowPose.meowMouth > 0.4, 'cuddle should open the mouth for the meow');
    assert.equal(playedAudio.length, 1, 'cuddle should create one cat-meow audio player');
    assert.equal(playedAudio[0].playCount, 1, 'cuddle should play exactly one meow');
    model.update(1 / 60, startedAt + 0.64 * duration);
    assert.equal(playedAudio[0].playCount, 1, 'cuddle must not repeat the meow in one action');
    assert.ok(playedAudio[0].src.includes('cat-meow.ec5984ee.mp3'),
      'cuddle should use the licensed cat recording');
  }
}

window.dispatchEvent(new CustomEvent('copycat-action', { detail: 'nap' }));
const expiryNow = Date.now() + 11000;
const expiredPose = model.update(1 / 60, expiryNow);
assert.ok(expiredPose, 'expired action update should still return the base pose');
renderer.draw(expiredPose, { scale: 1 }, expiryNow);
assert.equal(window.__copyCatActions.active, null, 'actions should expire automatically');
const receivesBeforeUnlock = model.receiveCount || 0;
model.receive({ seq: 9999, cursor: { x: 300, y: 180 }, keys: [], buttons: [], pulses: [], permissions: {} });
assert.equal(model.receiveCount || 0, receivesBeforeUnlock + 1,
  'host input frames should be accepted again after the action finishes');
const unlockedPointerEvent = { type: 'pointermove', cancelable: true, prevented: false, stopped: false, preventDefault() { this.prevented = true; }, stopImmediatePropagation() { this.stopped = true; } };
window.dispatchEvent(unlockedPointerEvent);
assert.equal(unlockedPointerEvent.stopped, false, 'user input should be restored after the action finishes');

window.__copyCatActions.stop();
assert.equal(window.__copyCatActions.active, null, 'stop should clear the active action');
assert.ok(requestedFrames >= actions.length + 1, 'each interaction should request a frame');

// A rendered active action must schedule its next frame even if the base
// model does not mark its own pose as active.
const beforeDrawRequests = requestedFrames;
window.dispatchEvent(new CustomEvent('copycat-action', { detail: 'drink' }));
const actionPose = model.update(1 / 60, Date.now() + 350);
renderer.draw(actionPose, { scale: 1 }, Date.now() + 350);
assert.ok(requestedFrames > beforeDrawRequests,
  'active action rendering should request the next animation frame');
assert.ok(drawCalls.length > 100, 'Canvas props and effects should be drawn');
const transformCalls = drawCalls.filter(([name]) => name === 'setTransform');
assert.equal(transformCalls.length, actions.length + 5,
  'each active action and the continuous-frame check should restore the captured scene transform for foreground rendering');

console.log(`Cat action smoke test passed (${actions.length} actions, ${drawCalls.length} Canvas calls).`);
