import { act, renderHook, waitFor } from "@testing-library/react";
import { useChat } from "@tanstack/ai-react";
import type { UIMessage } from "@tanstack/ai";
import { afterEach, describe, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createTaskConnection, taskChatErrorKey } from "./task-chat";

const msg = (id: string, role: "user" | "assistant", content: string): UIMessage => ({
  id,
  role,
  parts: [{ type: "text", content }],
});

function setup() {
  const onTask = vi.fn();
  const conn = createTaskConnection("t1", onTask);
  const hook = renderHook(() => useChat({ connection: conn.adapter, threadId: "t1", live: true }));
  return { conn, onTask, hook };
}

afterEach(() => vi.restoreAllMocks());

describe("createTaskConnection", () => {
  test("o snapshot vira o transcript do chat sem envio", async () => {
    const { conn, hook } = setup();
    act(() => conn.snapshot([msg("u1", "user", "oi"), msg("a1", "assistant", "olá")]));
    await waitFor(() => expect(hook.result.current.messages.map((m) => m.id)).toEqual(["u1", "a1"]));
    expect(hook.result.current.isLoading).toBe(false);
  });

  test("sendMessage continua a conversa e o run fecha quando a tarefa termina", async () => {
    const sent = vi
      .spyOn(api, "sendMessage")
      .mockResolvedValue({ id: "t1", status: "queued" } as Task);
    const { conn, onTask, hook } = setup();
    act(() => conn.snapshot([msg("u1", "user", "oi"), msg("a1", "assistant", "olá")]));

    act(() => void hook.result.current.sendMessage("e agora?"));
    await waitFor(() => expect(sent).toHaveBeenCalledWith("t1", "e agora?"));
    await waitFor(() => expect(onTask).toHaveBeenCalled());
    expect(hook.result.current.isLoading).toBe(true);

    // O status antigo ainda chega antes do daemon mudar para queued: não fecha o run.
    act(() => conn.status("completed", "olá"));
    expect(hook.result.current.isLoading).toBe(true);

    act(() => {
      conn.status("running", null);
      conn.snapshot([
        msg("u1", "user", "oi"),
        msg("a1", "assistant", "olá"),
        msg("u2", "user", "e agora?"),
        msg("a2", "assistant", "feito"),
      ]);
      conn.status("completed", "feito");
    });
    await waitFor(() => expect(hook.result.current.isLoading).toBe(false));
    expect(hook.result.current.messages.map((m) => m.id)).toEqual(["u1", "a1", "u2", "a2"]);
    expect(hook.result.current.error).toBeUndefined();
  });

  test("falha no envio vira erro do chat", async () => {
    vi.spyOn(api, "sendMessage").mockRejectedValue(new Error("a tarefa ainda está em execução"));
    const { hook } = setup();
    await act(async () => {
      await hook.result.current.sendMessage("oi").catch(() => {});
    });
    await waitFor(() => expect(hook.result.current.isLoading).toBe(false));
    expect(hook.result.current.error?.message).toContain("em execução");
  });

  test("tarefa que falha encerra o run com erro", async () => {
    vi.spyOn(api, "sendMessage").mockResolvedValue({ id: "t1", status: "queued" } as Task);
    const { conn, hook } = setup();
    act(() => void hook.result.current.sendMessage("quebre"));
    await waitFor(() => expect(hook.result.current.isLoading).toBe(true));
    act(() => {
      conn.status("running", null);
      conn.status("failed", "processo terminou com 1");
    });
    await waitFor(() => expect(hook.result.current.isLoading).toBe(false));
    expect(hook.result.current.error?.message).toContain("processo terminou");
    expect(taskChatErrorKey(hook.result.current.error)).toBeUndefined();
  });

  test.each([
    ["cancelled", "task.status.cancelled"],
    ["failed", "task.status.failed"],
  ] as const)("preserva a chave de tradução se a tarefa termina como %s sem resumo", async (status, key) => {
    vi.spyOn(api, "sendMessage").mockResolvedValue({ id: "t1", status: "queued" } as Task);
    const { conn, hook } = setup();
    act(() => void hook.result.current.sendMessage("continue"));
    await waitFor(() => expect(hook.result.current.isLoading).toBe(true));
    act(() => {
      conn.status("running", null);
      conn.status(status, null);
    });
    await waitFor(() => expect(taskChatErrorKey(hook.result.current.error)).toBe(key));
  });
});
