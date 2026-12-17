import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { providerDraftFromEntry } from "./gateway-model.ts";
import { action, entry, find, gatewayData, gatewayUI, nodes, text } from "./gateway-ui.test-helper.ts";

function codex(aggregate: boolean) {
  const commands: any[] = [];
  const ui = gatewayUI(async (command, args) => {
    commands.push([command, args]);
    return { status: "ok", message: "" };
  });
  ui.publishGatewayPayload(gatewayData());
  const saved: any[] = [];
  let connects = 0;
  const view = ui.mount(ui.RelayScreen, {
    form: { relayProfiles: [], relayProfilesEnabled: true }, onConnectGateway: () => connects++,
    actions: { showMessage: async () => {}, saveSettingsValue: async (settings: unknown) => saved.push(settings) },
  });
  if (aggregate) {
    const controls = ui.mount(find(view(), p => p.onAggregate))();
    action(ui.mount(find(controls, p => p.onAggregate))(), "聚合").onClick();
    assert.equal(connects, 1);
  }
  action(view(), "自定义配置").onClick();
  const props = find(view(), p => p.onSubmitDraft).props;
  assert.equal(props.scope, "codex");
  const adder = ui.mount(ui.ProviderAdder, props);
  const custom = () => find(adder(), p => p.form).props;
  return { commands, saved, custom, view };
}

test("Codex 直接打开自定义配置，取消后返回列表", () => {
  const { view, custom } = codex(false);
  const form = custom();
  assert.equal(form.form.mode, "custom");
  assert.equal(form.defaultProtocol, "responses");
  assert.equal(form.agentPicks, null);
  form.onCancel();
  assert.ok(!nodes(view()).some(n => n.props.onSubmitDraft));
});

test("空池切到聚合后自定义供应商写入共享池；直连按协议决定落点", async () => {
  for (const [aggregate, protocol, shared] of [[true, "responses", true], [false, "responses", false], [false, "anthropicMessages", true]] as const) {
    const { custom, commands, saved } = codex(aggregate);
    const draft = providerDraftFromEntry(entry("custom", { protocol }));
    custom().onSubmit({ ...draft, keys: "fake" });
    await new Promise<void>(resolve => setImmediate(resolve));
    const creates = commands.filter(([name]) => name === "create_gateway_provider");
    if (shared) {
      assert.equal(saved.length, 0);
      assert.equal(creates.length, 1);
      assert.equal(creates[0][1].input.protocol, protocol);
      assert.equal(creates[0][1].source, "custom");
    } else {
      assert.equal(creates.length, 0);
      assert.equal(saved[0].relayProfiles.at(-1).name, "custom");
    }
  }
});

test("Codex 与 Claude 只在 Key 冷却或供应商熔断时提供重置，命令指向所选供应商", () => {
  const calls: unknown[] = [];
  const ui = gatewayUI(async (cmd, args) => { calls.push([cmd, args]); return { status: "ok" }; });
  const data = gatewayData(entry("good"), entry("cooling"), entry("broken"));
  data.health.keys.push({ relayId: "cooling", keyId: "k", state: "cooling", remainingMs: 5000 });
  data.health.providers.push({ relayId: "broken", breakerOpen: true, remainingMs: null, consecutiveErrors: 3 });
  ui.publishGatewayPayload(data);
  const codex = ui.mount(ui.RelayScreen, { form: { relayProfiles: [], relayProfilesEnabled: true }, actions: {} });
  find(codex(), p => p.onAggregate).props.onAggregate();
  const list = ui.mount(find(codex(), p => p.mode && p.onAdd))();
  for (const page of [list, ui.mount(ui.ClaudeProviders)()]) {
    const { items, renderRow } = find(page, p => p.renderRow).props;
    const buttons = nodes(items.map((item: unknown) => renderRow(item))).filter(n => n.props.title === "重置 Key 状态");
    calls.length = 0;
    for (const button of buttons) button.props.onClick();
    assert.deepEqual(calls, ["cooling", "broken"].map(relayId => ["reset_gateway_key_health", { relayId }]));
  }
});

test("官方直连缺少配置时补建，切换未成功不能继续写登录身份", () => {
  // 该流程是 App 内部闭包，保留预演和身份写入之间的安全边界。
  const app = readFileSync(new URL("./App.tsx", import.meta.url), "utf8");
  const flow = app.slice(app.indexOf("const switchChatgptDirect"), app.indexOf("const codexToolEntry"));
  assert.match(flow, /needsDirectProvider[\s\S]*?"save_settings"[\s\S]*?"preview_gateway_disconnect"/);
  assert.match(flow, /const switched = await switchRelayProfile\([\s\S]*?if \(!switched\) return;[\s\S]*?"set_codex_login_identity"/);
});

test("Oak 授权后自动保存，重复绑定复用原供应商，关闭配置切换时只保存", async () => {
  const oak = { name: "Oak", baseUrl: "https://cn.oak.qingshukeji.top/v1", apiKey: "fixture", model: "test-model", modelList: "test-model" };
  const ui = gatewayUI(async command => command === "oak_bind_codex" ? oak : gatewayData());
  ui.publishGatewayPayload(gatewayData());
  let settings: any = { relayProfiles: [], relayProfilesEnabled: true };
  const switches: string[] = [];
  const errors: string[] = [];
  const view = ui.mount(ui.RelayScreen, {
    form: settings,
    actions: {
      refreshSettings: async () => settings,
      saveSettingsValue: async (next: any) => (settings = next),
      switchRelayProfile: async (next: any) => { switches.push(next.activeRelayId); return true; },
      showMessage: (_title: string, message: string, status: string) => { if (status === "failed") errors.push(message); },
    },
  });
  const bind = async () => {
    action(view(), "从 Oak 绑定").onClick();
    await new Promise<void>(resolve => setImmediate(resolve));
    assert.deepEqual(errors, []);
  };
  await bind();
  const profile = settings.relayProfiles.find((p: any) => p.name === "Oak");
  assert.equal(profile.baseUrl, oak.baseUrl);
  assert.equal(profile.apiKey, oak.apiKey);
  assert.equal(profile.model, oak.model);
  assert.deepEqual(switches, [profile.id]);
  settings = { ...settings, relayProfilesEnabled: false };
  await bind();
  assert.equal(settings.relayProfiles.filter((p: any) => p.name === "Oak").length, 1);
  assert.deepEqual(switches, [profile.id]);
});
