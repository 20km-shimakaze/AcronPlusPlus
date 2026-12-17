import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { it } from "node:test";
import { readAppSource } from "./app-source.test-helper.ts";

it("侧栏工具列表、设置等本地加载照常完成并释放隐藏窗口", async () => {
  const source = readAppSource();
  const effect = source.slice(source.indexOf("    void refreshTools(true);"));
  const startup = effect.slice(0, effect.indexOf("  }, []);"));
  const events: string[] = [];
  const noOp = async () => {};
  const dependencies = {
    refreshTools: async () => { events.push("tools"); },
    run: async (task: () => Promise<unknown>) => await task(),
    call: async () => ({ showUpdate: false }),
    consumePendingManagerNavigation: async () => false,
    setRoute: noOp,
    checkUpdate: noOp,
    refreshOverview: noOp,
    refreshSettings: async () => { events.push("settings"); return null; },
    setupChecking: false,
    resolveSetupAutoOpen: async () => false,
    markSetupSeen: noOp,
    setSetupOpen: noOp,
    setWizardOpen: noOp,
    setSetupChecking: noOp,
    setSettingsFocus: noOp,
    refreshEnvConflicts: noOp,
    refreshProviderSyncTargets: noOp,
    refreshPendingProviderImport: noOp,
    refreshPendingDreamSkinCommunity: noOp,
    refreshPendingExtensionInstall: noOp,
    refreshPendingResourceImport: noOp,
    releaseMainWindowWhenHidden: () => { events.push("release"); },
  };
  // 仅去掉 TS 泛型，让实际启动 effect 在受控异步依赖中运行。
  new Function(...Object.keys(dependencies), startup.replace(/call<StartupResult>/g, "call"))(
    ...Object.values(dependencies),
  );
  await new Promise((resolve) => setImmediate(resolve));
  assert.ok(events.includes("tools"), "工具列表也应已加载");
  assert.ok(events.includes("settings"), "设置也应已加载");
  assert.ok(events.includes("release"), "走完就按轻量模式释放隐藏窗口");
});
