import { beforeEach, expect, it, vi } from "vitest";
import { requestedKit, UnknownKitError, withPluginKit } from "@/lib/plugin-kit";
import { createBridge } from "./bridge";

type Message = Record<string, unknown> & { id?: number; method?: string; params?: Record<string, unknown> };

/** Uma tela de mentira: guarda o que ela manda ao app e entrega o que ele manda a ela. */
function screen() {
  const sent: Message[] = [];
  const parent = { postMessage: (message: Message) => sent.push(message) };
  const events = new EventTarget();
  const win = Object.assign(events, { parent, document }) as unknown as Window;
  const deliver = async (data: Message, source: unknown = parent) => {
    events.dispatchEvent(Object.assign(new Event("message"), { data: { jsonrpc: "2.0", ...data }, source }));
    await new Promise((done) => setTimeout(done));
  };
  const av = createBridge(win);
  const last = (method: string) => sent.findLast((message) => message.method === method);
  const start = (hostContext = {}) => deliver({ id: last("ui/initialize")!.id, result: { hostContext } });
  return { av, sent, last, deliver, start };
}
let s: ReturnType<typeof screen>;
beforeEach(() => { s = screen(); });

it("se apresenta sozinha e entrega o contexto a quem chega depois", async () => {
  await s.start({ theme: "dark", locale: "pt-BR", displayMode: "inline", "agent-vision/panel": false });
  expect(s.last("ui/notifications/initialized")).toBeTruthy();
  const seen = vi.fn();
  const off = s.av.on("context", seen);
  expect(seen).toHaveBeenLastCalledWith(expect.objectContaining({ theme: "dark", panel: false }));
  await s.deliver({ method: "ui/notifications/host-context-changed", params: { theme: "light" } });
  // O mesmo contexto de novo não é uma mudança.
  await s.deliver({ method: "ui/notifications/host-context-changed", params: { theme: "light", displayMode: "inline" } });
  expect(seen).toHaveBeenCalledTimes(2);
  // Uma mudança parcial não apaga o resto.
  expect(seen).toHaveBeenLastCalledWith(expect.objectContaining({ theme: "light", displayMode: "inline" }));
  off();
  await s.deliver({ method: "ui/notifications/host-context-changed", params: { theme: "dark" } });
  expect(seen).toHaveBeenCalledTimes(2);
});

it("chama a ferramenta, lê o JSON e transforma o erro dela em exceção", async () => {
  const answer = async (result: Record<string, unknown>) => {
    const reply = s.av.call("contar", { a: 1 });
    await s.deliver({ id: s.last("tools/call")!.id, result });
    return reply;
  };
  expect(await answer({ content: [{ type: "text", text: '{"total":3}' }] })).toEqual({ total: 3 });
  expect(await answer({ content: [{ type: "text", text: "olá" }] })).toBe("olá");
  expect(await answer({ structuredContent: { b: 2 }, content: [] })).toEqual({ b: 2 });
  expect(s.last("tools/call")!.params).toEqual({ name: "contar", arguments: { a: 1 } });
  const failed = s.av.call("contar");
  void s.deliver({ id: s.last("tools/call")!.id, result: { isError: true, content: [{ type: "text", text: "sem rede" }] } });
  await expect(failed).rejects.toThrow("sem rede");
});

it("guarda o resultado que chega antes de alguém escutar, uma vez só, e ignora outra origem", async () => {
  const result = (n: number) => ({ method: "ui/notifications/tool-result", params: { content: [{ type: "text", text: `{"n":${n}}` }] } });
  await s.deliver(result(9), {});
  await s.deliver(result(1));
  const first = vi.fn();
  const second = vi.fn();
  s.av.on("result", first);
  s.av.on("result", second);
  expect(first.mock.calls).toEqual([[{ n: 1 }]]);
  expect(second).not.toHaveBeenCalled();
});

it("só se despede depois de a tela gravar, mesmo se a gravação falhar", async () => {
  let saved = () => {};
  s.av.on("close", () => new Promise<void>((done) => { saved = done; }));
  s.av.on("close", () => { throw new Error("falhou"); });
  await s.deliver({ id: 77, method: "ui/resource-teardown" });
  expect(s.sent.some((message) => message.id === 77)).toBe(false);
  saved();
  await vi.waitFor(() => expect(s.sent.find((message) => message.id === 77)).toMatchObject({ result: {} }));
});

it("entrega o kit só a quem pede, num script que nada fecha antes da hora", async () => {
  const page = '<head><meta name="agent-vision-ui" content="1"></head><p>oi</p>';
  expect(requestedKit(page)).toBe("1");
  expect(requestedKit("<p>agent-vision-ui</p>")).toBeNull();
  expect(requestedKit(`<script>const exemplo = '${page}'</script>`)).toBeNull();
  await expect(withPluginKit(page, "2")).rejects.toBeInstanceOf(UnknownKitError);
  const parsed = new DOMParser().parseFromString(await withPluginKit(page, "1"), "text/html");
  expect(parsed.querySelectorAll("script")).toHaveLength(1);
  expect(parsed.body.textContent?.trim()).toBe("oi");
  // Um script só: sem rede, um `import()` de outro arquivo falharia dentro da tela.
  expect(parsed.querySelector("script")!.textContent).not.toMatch(/\bimport\s*\(/);
}, 30_000);
