import { afterEach, expect, test, vi } from "vitest";
import { createReporter, describeError, describeFreeze, installUiLog, isFreeze, reportUiError } from "@/lib/ui-log";

afterEach(() => {
  delete (window as Window & { __TAURI__?: unknown }).__TAURI__;
  vi.unstubAllGlobals();
});

test("o mesmo erro sai uma vez por minuto, com a conta dos repetidos", () => {
  let now = 1_000_000;
  const send = vi.fn();
  const report = createReporter(send, () => now);
  for (let i = 0; i < 5; i++) report("error", "Error: caiu");
  expect(send).toHaveBeenCalledTimes(1);
  now += 60_000;
  report("error", "Error: caiu");
  expect(send).toHaveBeenLastCalledWith("error", "Error: caiu\n(mais 4 iguais desde o último aviso)");
});

test("um laço de erros diferentes tem um teto por minuto", () => {
  let now = 1_000_000;
  const send = vi.fn();
  const report = createReporter(send, () => now);
  for (let i = 0; i < 500; i++) report("error", `Error: item ${i}`);
  expect(send).toHaveBeenCalledTimes(30);
  now += 60_000;
  report("error", "Error: depois");
  expect(send).toHaveBeenCalledTimes(31);
});

test("o erro vai com o rastro e a causa, e um valor qualquer não sai por extenso", () => {
  const error = new Error("não abriu", { cause: new TypeError("sem rede") });
  const text = describeError(error);
  expect(text).toMatch(/^Error: não abriu\n\s+at /);
  expect(text).toContain("causa: TypeError: sem rede");
  expect(text.match(/não abriu/g)).toHaveLength(1);
  expect(describeError({ prompt: "segredo" })).toBe("valor lançado sem ser um erro (object)");
  expect(describeError("texto da conversa")).toBe("valor lançado sem ser um erro (string)");
});

test("o erro do JSON.parse não leva o texto que estava sendo lido", () => {
  let caught: unknown;
  try { JSON.parse("conteudo do arquivo"); } catch (e) { caught = e; }
  expect((caught as Error).message).toContain("conteudo");
  expect(describeError(caught)).toMatch(/^SyntaxError: JSON inválido\n\s+at /);
  expect(describeError(caught)).not.toContain("conteudo");
});

test("a janela escondida não conta como travada", () => {
  const frame = (duration: number, blockingDuration?: number) => ({ duration, blockingDuration }) as unknown as PerformanceEntry;
  expect(isFreeze(frame(1600, 1550))).toBe(true);
  expect(isFreeze(frame(90_000, 0))).toBe(false);
  expect(isFreeze(frame(900, 850))).toBe(false);
});

test("a travada diz quanto durou e qual script pesou", () => {
  const frame = {
    duration: 4210.4,
    scripts: [
      { duration: 20, invoker: "TimerHandler:setTimeout", sourceURL: "", sourceFunctionName: "", sourceCharPosition: -1 },
      { duration: 4100.2, invoker: "BUTTON.onclick", sourceURL: "http://tauri.localhost/assets/index-abc.js?v=1", sourceFunctionName: "layout", sourceCharPosition: 1234 },
    ],
  } as unknown as PerformanceEntry;
  expect(describeFreeze(frame)).toBe("4210 ms; 4100 ms em BUTTON.onclick (layout em index-abc.js:1234)");
  expect(describeFreeze({ duration: 1500 } as PerformanceEntry)).toBe("1500 ms");
});

test("no desktop, os erros soltos vão para o app com a tela, sem a busca; no navegador, nada é enviado", () => {
  installUiLog();
  expect(() => reportUiError(new Error("no navegador"))).not.toThrow();

  const invoke = vi.fn(async (_command: string, _args: { kind: string; message: string; place: string }) => undefined);
  (window as Window & { __TAURI__?: unknown }).__TAURI__ = { core: { invoke } };
  window.location.hash = "#/tasks/abc?q=palavra";
  installUiLog();
  expect(invoke).toHaveBeenCalledWith("ui_report", { kind: "ready", message: "", place: "/tasks/abc" });

  window.dispatchEvent(new ErrorEvent("error", { error: new Error("solto"), message: "Uncaught Error: solto" }));
  window.dispatchEvent(new ErrorEvent("error", { message: "ResizeObserver loop completed with undelivered notifications." }));
  const rejection = (reason: unknown) => window.dispatchEvent(Object.assign(new Event("unhandledrejection"), { reason }));
  rejection(new DOMException("cancelado", "AbortError"));
  rejection(new Error("promessa"));
  reportUiError(new Error("na tela"), "\n    at Board");
  // Quem espera o erro dos filhos, como o painel do agent, não o manda.
  class Guard { static expectsErrors = true; }
  reportUiError(new Error("object with keys {CPF 123}"), "", new Guard());

  const sent = invoke.mock.calls.map(([, args]) => args).filter((args) => args.kind === "error");
  expect(sent.map((args) => args.message.split("\n")[0])).toEqual(["Error: solto", "Error: promessa", "Error: na tela"]);
  expect(sent[2]!.message).toMatch(/at Board$/);
  window.location.hash = "";
});
