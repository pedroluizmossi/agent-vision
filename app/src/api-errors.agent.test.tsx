import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api } from "@/api";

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

  // Sem corpo, fica a mensagem genérica com o código.
  respond(500, "");
  expect(((await api.health().catch((e: unknown) => e)) as ApiError).status).toBe(500);
});
