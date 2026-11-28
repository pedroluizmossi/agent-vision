import { afterEach, expect, test, vi } from "vitest";
import i18next from "i18next";
import { ApiError, api } from "@/api";
import "@/lib/i18n";

afterEach(() => vi.unstubAllGlobals());

const respond = (status: number, body: string) =>
  vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status })));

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
