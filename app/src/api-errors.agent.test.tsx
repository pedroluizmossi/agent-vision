import { afterEach, expect, test, vi } from "vitest";
import i18next from "i18next";
import { ApiError, api } from "@/api";
import "@/lib/i18n";
import { errorReason } from "@/lib/system-diagnostics";

afterEach(() => vi.unstubAllGlobals());

const respond = (status: number, body: string) =>
  vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status })));

test("sem resposta do daemon, o erro sai no idioma do app, e o cancelamento passa como veio", async () => {
  const failure = new TypeError("Failed to fetch");
  vi.stubGlobal("fetch", vi.fn(async () => { throw failure; }));
  const error = (await api.health().catch((e: unknown) => e)) as Error;
  expect(error).not.toBeInstanceOf(ApiError);
  expect(error.message).toBe(i18next.t("error.network"));
  expect(error.cause).toBe(failure);
  expect(errorReason(error).reason).toBe("network");

  const aborted = new DOMException("cancelado", "AbortError");
  vi.stubGlobal("fetch", vi.fn(async () => { throw aborted; }));
  await expect(api.health()).rejects.toBe(aborted);
});

test("o erro do daemon mostra a mensagem em JSON ou o texto puro da recusa", async () => {
  respond(403, JSON.stringify({ error: "o terminal só abre em pastas de projetos ou de tarefas" }));
  await expect(api.health()).rejects.toThrow("o terminal só abre em pastas de projetos ou de tarefas");

  // Um daemon de outra versão recusa o corpo com texto puro do axum.
  respond(400, "Failed to deserialize the JSON body into the target type: agent: invalid type: null");
  const error = await api.health().catch((e: unknown) => e);
  expect(error).toBeInstanceOf(ApiError);
  expect((error as ApiError).message).toContain("invalid type: null");
  expect((error as ApiError).status).toBe(400);

  // Erro de texto fixo: o app traduz pelo `code` em vez de mostrar o texto do daemon.
  respond(409, JSON.stringify({ error: "a tarefa 1234 ainda está em execução", code: "task_busy" }));
  const busy = (await api.health().catch((e: unknown) => e)) as ApiError;
  expect(busy.code).toBe("task_busy");
  expect(busy.message).toBe(i18next.t("error.code.task_busy"));
  expect(busy.message).not.toContain("1234");
  // Os outros códigos trazem o motivo no texto, que fica como veio.
  respond(400, JSON.stringify({ error: "o prompt não pode ser vazio", code: "invalid" }));
  await expect(api.health()).rejects.toThrow("o prompt não pode ser vazio");

  // Sem corpo, fica a mensagem genérica com o código.
  respond(500, "");
  expect(((await api.health().catch((e: unknown) => e)) as ApiError).status).toBe(500);
});

test("os erros de texto fixo das outras máquinas saem no idioma do app, e os que levam o motivo dela ficam como vieram", async () => {
  const before = i18next.language;
  const codes = ["bad_addr", "addr_needed", "machines_off", "not_listening", "machine_not_found", "catalog_not_found", "remote_task_not_found", "offline", "machine_offline", "machine_timeout",
    "not_accepted", "detached", "already_sent", "action_not_found", "not_unsure", "not_joined", "not_shared"];
  for (const language of ["en", "pt-BR"]) {
    await i18next.changeLanguage(language);
    for (const code of codes) {
      respond(409, JSON.stringify({ error: "texto do daemon", code }));
      const error = (await api.health().catch((e: unknown) => e)) as ApiError;
      expect(error.code).toBe(code);
      expect(error.message, `${language} ${code}`).toBe(i18next.t(`error.code.${code}`));
      expect(error.message, `${language} ${code}`).not.toMatch(/^(error\.code|texto do daemon)/);
    }
  }
  await i18next.changeLanguage(before);
  for (const code of ["denied", "conflict", "busy", "machine_refused", "publish_warn"]) {
    respond(409, JSON.stringify({ error: "servidor recusou: o motivo", code }));
    await expect(api.health()).rejects.toThrow("servidor recusou: o motivo");
  }
});
