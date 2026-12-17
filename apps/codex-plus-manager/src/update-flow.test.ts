import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("管理器不注册应用更新命令，也没有后台更新任务", () => {
  const source = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
  for (const path of ["App.tsx", "../src-tauri/src/lib.rs", "../src-tauri/src/commands.rs"]) {
    assert.doesNotMatch(source(path), /\b(check_update|download_update|perform_update|skip_update_version|install_update|check_for_update_with_channel)\b/);
  }
  assert.doesNotMatch(source("AppSidebar.tsx"), /app-settings-update/);
});
