import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderHook, waitFor } from "@testing-library/react";
import i18next from "i18next";
import type { ReactNode } from "react";
import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api, resetDaemonAuth } from "@/api";
import { useDaemonSync } from "@/lib/daemon";
import "@/lib/i18n";

type TauriWindow = Window & { __TAURI__?: unknown };

afterEach(() => {
  vi.unstubAllGlobals();
  delete (window as TauriWindow).__TAURI__;
  resetDaemonAuth();
});

/** O `fetch` responde vazio e guarda a URL e os cabeçalhos de cada pedido. */
function recordFetch(status = 200, body = "") {
  const calls: { url: string; headers: Record<string, string> }[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      calls.push({ url, headers: (init?.headers ?? {}) as Record<string, string> });
      return new Response(body, { status });
    }),
  );
  return calls;
}

class Socket {
  static last: Socket;
  readyState = 0;
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor(readonly url: string, readonly protocols?: string[]) {
    Socket.last = this;
  }
  send() {}
  close() {}
}

test("no desktop o app manda o token do shell no cabeçalho e nos subprotocolos", async () => {
  const invoke = vi.fn(async () => "abc123");
  (window as TauriWindow).__TAURI__ = { core: { invoke } };
  const calls = recordFetch(200, "{}");

  await api.ready();
  await api.health();
  await api.submit({ agent: "claude_code", prompt: "oi", cwd: "/tmp" });
  await api.exportTask("t1", false);
  await api.taskPatch("t1");
  await api.exportTasksCsv({}, ",");

  expect(invoke).toHaveBeenCalledTimes(1);
  expect(invoke).toHaveBeenCalledWith("daemon_token");
  expect(calls[0].url).toBe("http://127.0.0.1:7317/api/health");
  for (const call of calls) expect(call.headers.Authorization).toBe("Bearer abc123");
  expect(calls[1].headers["Content-Type"]).toBe("application/json");
  expect(calls.map((c) => c.url.split("?")[0])).toEqual([
    "http://127.0.0.1:7317/api/health",
    "http://127.0.0.1:7317/api/tasks",
    "http://127.0.0.1:7317/api/tasks/t1/export",
    "http://127.0.0.1:7317/api/tasks/t1/patch",
    "http://127.0.0.1:7317/api/tasks/export.csv",
  ]);

  expect(api.wsProtocols()).toEqual(["av.v1", "av.token.abc123"]);
  expect(api.wsUrl()).toBe("ws://127.0.0.1:7317/api/ws");
  expect(api.terminalWsUrl("x")).toBe("ws://127.0.0.1:7317/api/terminals/x/ws");
  expect(api.serviceWsUrl("y")).toBe("ws://127.0.0.1:7317/api/services/y/ws");

  // O WebSocket do barramento abre com os subprotocolos.
  vi.stubGlobal("WebSocket", Socket);
  const qc = new QueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
  renderHook(() => useDaemonSync(), { wrapper });
  await waitFor(() => expect(Socket.last?.url).toBe("ws://127.0.0.1:7317/api/ws"));
  expect(Socket.last.protocols).toEqual(["av.v1", "av.token.abc123"]);
});

test("no navegador o app usa o proxy do Vite e não vê o token", async () => {
  const calls = recordFetch(200, "{}");
  await api.health();
  expect(calls[0].url).toBe("/api/health");
  expect(calls[0].headers.Authorization).toBeUndefined();
  expect(api.wsProtocols()).toEqual(["av.v1"]);
  expect(api.wsUrl()).toBe(`ws://${window.location.host}/api/ws`);
});

test("credencial recusada vira uma mensagem clara", async () => {
  recordFetch(401, JSON.stringify({ error: "credencial ausente ou inválida", code: "unauthorized" }));
  const error = (await api.tasks().catch((e: unknown) => e)) as ApiError;
  expect(error).toBeInstanceOf(ApiError);
  expect(error.status).toBe(401);
  expect(error.code).toBe("unauthorized");
  expect(error.message).toBe(i18next.t("error.code.unauthorized"));
});
