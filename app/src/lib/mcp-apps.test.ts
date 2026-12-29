import { afterEach, expect, test, vi } from "vitest";
import { consumePendingSidePanelPayload, inlineMcpAppOf, openMcpAppInSidePanel, publishMcpAppToolResult, subscribeMcpAppUpdates, toolSource } from "./mcp-apps";

const URI = "ui://quadro/board.html";
const board = (id: string, more: object = {}) => JSON.stringify({ meta: { id, title: "Plano" }, ...more });
const catalog = [
  { name: "quadro__get", source: "plugin:quadro", ui_uri: URI },
  { name: "loja_1__buy", source: "mcp:loja_1", ui_uri: "ui://loja/app" },
];
const stops: (() => void)[] = [];
afterEach(() => stops.splice(0).forEach((stop) => stop()));

test("a fonte sai do nome que cada CLI dá à ferramenta", () => {
  for (const name of ["mcp__agent_vision__quadro__get", "mcp__agent-vision__quadro__get", "agent_vision.quadro__get", "agent-vision/quadro__get", "quadro__get"]) {
    expect(toolSource(name)).toBe("quadro");
  }
  expect(toolSource("av_call", { name: "quadro__get" })).toBe("quadro");
  for (const name of ["Bash", "mcp__agent_vision__delegate", "mcp__outro__x__y", "av_call", "quadro__"]) expect(toolSource(name)).toBeNull();
});

test("a interface sai do catálogo da tarefa, também a de uma conexão", () => {
  expect(inlineMcpAppOf("agent_vision.quadro__get", {}, board("b1"), catalog)).toMatchObject({ kind: "plugin", sourceId: "quadro", uri: URI, title: "Plano" });
  expect(inlineMcpAppOf("mcp__agent_vision__loja_1__buy", {}, "ok", catalog)).toMatchObject({ kind: "connection", sourceId: "loja_1" });
  expect(inlineMcpAppOf("quadro__outra", {}, board("b1"), catalog)).toBeNull();
});

test("sem o catálogo vale o endereço do resultado, e um endereço estranho não vale", () => {
  const withUri = (uri: string) => inlineMcpAppOf("quadro__get", {}, board("b1", { _meta: { ui: { resourceUri: uri } } }));
  expect(withUri(URI)?.uri).toBe(URI);
  for (const uri of ["https://a.com", "ui://a/../b", "ui://a b", "ui://"]) expect(withUri(uri)).toBeNull();
});

test("de um resultado cortado a interface recebe só o item", () => {
  const app = inlineMcpAppOf("quadro__get", {}, board("b1", { scene: "x".repeat(50) }).slice(0, 60), catalog);
  expect(app?.toolResult).toEqual({ content: [{ type: "text", text: board("b1") }] });
});

test("um cartão só ouve o próprio item; o painel ouve todos", () => {
  const [card, panel] = [vi.fn(), vi.fn()];
  stops.push(subscribeMcpAppUpdates("plugin", "quadro", { panel: false, item: "b1", deliver: card }));
  stops.push(subscribeMcpAppUpdates("plugin", "quadro", { panel: true, deliver: panel }));
  publishMcpAppToolResult("mcp__agent_vision__quadro__get", {}, board("b2"));
  expect(card).not.toHaveBeenCalled();
  publishMcpAppToolResult("av_call", { name: "quadro__get" }, board("b1"));
  expect(card).toHaveBeenCalledOnce();
  expect(panel).toHaveBeenCalledTimes(2);
});

test("abrir no painel vai ao painel aberto ou espera ele montar, e nunca muda os cartões", () => {
  const [card, panel] = [vi.fn(), vi.fn()];
  const result = { content: [{ type: "text", text: board("b2") }] };
  stops.push(subscribeMcpAppUpdates("plugin", "quadro", { panel: false, item: "b1", deliver: card }));
  openMcpAppInSidePanel("quadro", result);
  expect(consumePendingSidePanelPayload("quadro")).toEqual(result);
  expect(consumePendingSidePanelPayload("quadro")).toBeUndefined();
  stops.push(subscribeMcpAppUpdates("plugin", "quadro", { panel: true, deliver: panel }));
  openMcpAppInSidePanel("quadro", result);
  expect(panel).toHaveBeenCalledWith(result);
  expect(consumePendingSidePanelPayload("quadro")).toBeUndefined();
  expect(card).not.toHaveBeenCalled();
});
