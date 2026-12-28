import assert from "node:assert/strict";
import { test } from "node:test";
import {
  clampWidth,
  panelDockViewport,
  panelLimits,
  resizeStep,
  SIDEBAR_DEFAULT_WIDTH,
  sidebarDockViewport,
  sidebarLimits,
} from "./shellLayout";

test("the sidebar floats below 980px, and sooner when it is wide", () => {
  assert.equal(sidebarDockViewport(208), 980);
  assert.equal(sidebarDockViewport(SIDEBAR_DEFAULT_WIDTH), 980);
  assert.equal(sidebarDockViewport(480), 1120);
});

test("the panel floats below 1100px, and sooner beside a wide sidebar", () => {
  assert.equal(panelDockViewport(0), 1100);
  assert.equal(panelDockViewport(SIDEBAR_DEFAULT_WIDTH), 1100);
  assert.equal(panelDockViewport(480), 1280);
});

test("a docked sidebar leaves the main region 640px, or 480px beside a panel", () => {
  assert.deepEqual(sidebarLimits(1440), { min: 208, max: 480 });
  assert.deepEqual(sidebarLimits(1000), { min: 208, max: 360 });
  assert.deepEqual(sidebarLimits(1100, true), { min: 208, max: 300 });
  // A sidebar kept docked in a narrow window can still be made as small as it gets.
  assert.deepEqual(sidebarLimits(700), { min: 208, max: 208 });
});

test("a docked panel leaves the main region 480px", () => {
  assert.deepEqual(panelLimits(1440, 256), { min: 320, max: 704 });
  assert.deepEqual(panelLimits(1920, 256), { min: 320, max: 720 });
  assert.deepEqual(panelLimits(1100, 256), { min: 320, max: 364 });
  assert.deepEqual(panelLimits(1000, 256), { min: 320, max: 320 });
});

test("a width is whole pixels within its limits", () => {
  const range = { min: 208, max: 480 };
  assert.equal(clampWidth(256.6, range), 257);
  assert.equal(clampWidth(100, range), 208);
  assert.equal(clampWidth(900, range), 480);
  assert.equal(clampWidth(Number.NaN, range), 208);
});

test("arrow keys move the separator by 8, or 32 with Shift", () => {
  const range = { min: 208, max: 480 };
  assert.equal(resizeStep("ArrowRight", false, 256, range), 264);
  assert.equal(resizeStep("ArrowRight", true, 256, range), 288);
  assert.equal(resizeStep("ArrowLeft", false, 256, range), 248);
  assert.equal(resizeStep("ArrowUp", false, 256, range), 264);
  assert.equal(resizeStep("ArrowDown", true, 256, range), 224);
  assert.equal(resizeStep("ArrowRight", true, 470, range), 480);
  assert.equal(resizeStep("ArrowLeft", true, 216, range), 208);
});

test("the panel's separator is on its left, so ArrowLeft widens it", () => {
  const range = { min: 320, max: 720 };
  assert.equal(resizeStep("ArrowLeft", false, 420, range, "start"), 428);
  assert.equal(resizeStep("ArrowRight", false, 420, range, "start"), 412);
  assert.equal(resizeStep("ArrowUp", false, 420, range, "start"), 428);
});

test("Home and End go to the limits, and other keys do nothing", () => {
  const range = { min: 208, max: 300 };
  assert.equal(resizeStep("Home", false, 256, range), 208);
  assert.equal(resizeStep("End", false, 256, range), 300);
  assert.equal(resizeStep("Enter", false, 256, range), null);
  assert.equal(resizeStep("a", true, 256, range), null);
});
