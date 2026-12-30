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
  stops.push(subscribeMcpAppUpdates("plugin", "quadro", { panel: false, taskId: "t1", uri: URI, item: "b1", deliver: card }));
  stops.push(subscribeMcpAppUpdates("plugin", "quadro", { panel: true, deliver: panel }));
  publishMcpAppToolResult("t1", "mcp__agent_vision__quadro__get", {}, board("b2"), catalog);
  expect(card).not.toHaveBeenCalled();
  publishMcpAppToolResult("t1", "av_call", { name: "quadro__get" }, board("b1"), catalog);
  expect(card).toHaveBeenCalledOnce();
  // Uma ferramenta sem interface própria também mudou o item.
  publishMcpAppToolResult("t1", "quadro__add", {}, board("b1"), catalog);
  expect(card).toHaveBeenCalledTimes(2);
  expect(panel).toHaveBeenCalledTimes(3);
});

test("um cartão não recebe o resultado de outra tarefa, de outra interface nem de um item que não se sabe qual é", () => {
  const [board1, map] = [vi.fn(), vi.fn()];
  stops.push(subscribeMcpAppUpdates("plugin", "quadro", { panel: false, taskId: "t1", uri: URI, item: "b1", deliver: board1 }));
  stops.push(subscribeMcpAppUpdates("connection", "loja_1", { panel: false, taskId: "t1", uri: "ui://loja/app", deliver: map }));
  publishMcpAppToolResult("t2", "quadro__get", {}, board("b1"), catalog);
  publishMcpAppToolResult("t1", "quadro__get", {}, board("b1"), [{ name: "quadro__get", source: "plugin:quadro", ui_uri: "ui://quadro/outra.html" }]);
  publishMcpAppToolResult("t1", "loja_1__buy", {}, "Roma", catalog);
  expect(board1).not.toHaveBeenCalled();
  expect(map).not.toHaveBeenCalled();
});

test("ao vivo, um resultado cortado também vira só o item", () => {
  const panel = vi.fn();
  stops.push(subscribeMcpAppUpdates("plugin", "quadro", { panel: true, deliver: panel }));
  publishMcpAppToolResult("t1", "quadro__get", {}, board("b1", { scene: "x".repeat(50) }).slice(0, 60), catalog);
  expect(panel).toHaveBeenCalledExactlyOnceWith({ content: [{ type: "text", text: board("b1") }] }, "t1");
});

test("sem item, cada chamada é uma interface; com item, a mesma", () => {
  const key = (text: string, call: string) => inlineMcpAppOf("loja_1__buy", {}, text, catalog, call)?.dedupeKey;
  expect(key("Paris", "c1")).not.toBe(key("Roma", "c2"));
  expect(key(board("b1"), "c1")).toBe(key(board("b1"), "c2"));
});

test("abrir no painel vai ao painel aberto ou espera ele montar, e nunca muda os cartões", () => {
  const [card, panel] = [vi.fn(), vi.fn()];
  const result = { content: [{ type: "text", text: board("b2") }] };
  stops.push(subscribeMcpAppUpdates("plugin", "quadro", { panel: false, item: "b1", deliver: card }));
  // A marca diz à interface que o usuário pediu este item, e o resultado da conversa fica como estava.
  const opened = { ...result, _meta: { "agent-vision/open": true } };
  openMcpAppInSidePanel("quadro", result);
  expect(consumePendingSidePanelPayload("quadro")).toEqual(opened);
  expect(result).not.toHaveProperty("_meta");
  expect(consumePendingSidePanelPayload("quadro")).toBeUndefined();
  stops.push(subscribeMcpAppUpdates("plugin", "quadro", { panel: true, deliver: panel }));
  openMcpAppInSidePanel("quadro", result);
  expect(panel).toHaveBeenCalledWith(opened);
  expect(consumePendingSidePanelPayload("quadro")).toBeUndefined();
  expect(card).not.toHaveBeenCalled();
});
