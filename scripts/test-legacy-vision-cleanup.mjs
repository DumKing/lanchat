import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const appVue = readFileSync("src/App.vue", "utf8");

// 断言启动时清除两个已移除视觉功能的历史本地设置键
assert.match(
  appVue,
  /localStorage\.removeItem\(\s*["']lanchat\.camera-alert-popup\.v1["']\s*\)/,
  "App.vue 应在启动时清除 lanchat.camera-alert-popup.v1",
);
assert.match(
  appVue,
  /localStorage\.removeItem\(\s*["']lanchat\.face-monitor-settings\.v1["']\s*\)/,
  "App.vue 应在启动时清除 lanchat.face-monitor-settings.v1",
);

// 断言不再对这两个旧键做任何读取或写入
assert.doesNotMatch(
  appVue,
  /localStorage\.(?:getItem|setItem)\(\s*["']lanchat\.camera-alert-popup\.v1["']/,
  "App.vue 不应再读写 lanchat.camera-alert-popup.v1",
);
assert.doesNotMatch(
  appVue,
  /localStorage\.(?:getItem|setItem)\(\s*["']lanchat\.face-monitor-settings\.v1["']/,
  "App.vue 不应再读写 lanchat.face-monitor-settings.v1",
);

console.log("legacy vision localStorage cleanup checks passed");
