// O `@` com o que mora num serviço (ADR 0128): issues, pull requests e itens de plugin.
import { QueryClientProvider } from "@tanstack/react-query";
import { renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { useRemoteContext } from "@/hooks/use-remote-context";
import { contextGroups, contextKey } from "@/lib/context/registry";
import { keys, queryClient } from "@/lib/daemon/cache";
import official from "@/bindings/providers.json";

const item = (id: string, title: string, state = "open") => ({ provider: "github", id, title, kind: null, state });

beforeEach(() => {
  const providers = [...official, { id: "notas", label: "Notas", enabled: true, capabilities: ["context_items"], work_items: {} }];
  vi.spyOn(api, "providers").mockResolvedValue(providers as never);
  queryClient.setQueryData(keys.providers, providers);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([{ provider: "github", available: true }] as never);
  vi.spyOn(api, "workItems").mockResolvedValue([item("12", "Login aceita senha vazia")] as never);
  vi.spyOn(api, "workItem").mockResolvedValue(item("40", "Já fechada", "closed") as never);
  vi.spyOn(api, "projectPulls").mockResolvedValue([{ number: 7, title: "Arruma o login", branch: "fix/login" }]);
  vi.spyOn(api, "projectPull").mockRejectedValue(new Error("não é um pull request"));
  vi.spyOn(api, "contextItems").mockResolvedValue([{ id: "p/1", title: "Decisão do login", detail: "Time" }]);
});

afterEach(() => {
  queryClient.clear();
  vi.restoreAllMocks();
});

const open = (query: string, enabled = true) => renderHook(({ q }) => useRemoteContext("p1", enabled, q), {
  initialProps: { q: query }, wrapper: ({ children }) => <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>,
});

test("o menu junta issues, pull requests e itens de plugin, cada um no seu grupo", async () => {
  const { result } = open("");
  await waitFor(() => expect(result.current.options).toHaveLength(3));
  const groups = contextGroups({ files: [], folders: [], options: result.current.options }, "");
  expect(groups.map((g) => [g.id, g.name])).toEqual([["workItems", undefined], ["pulls", undefined], ["plugin.notas", "Notas"]]);
  expect(result.current.options.map((o) => [o.label, o.detail])).toEqual([
    ["#12 Login aceita senha vazia", "open"], ["#7 Arruma o login", "fix/login"], ["Decisão do login", "Time"],
  ]);
  expect(new Set(result.current.options.map((o) => contextKey(o.ref))).size).toBe(3);
});

test("o número acha também o item fechado, e uma fonte que falha não esconde as outras", async () => {
  vi.mocked(api.workItems).mockRejectedValue(new Error("fora do ar"));
  const { result } = open("#40");
  await waitFor(() => expect(result.current.options.map((o) => o.label)).toContain("#40 Já fechada"));
  await waitFor(() => expect(result.current.loading).toBe(false));
  expect(api.workItem).toHaveBeenCalledWith("p1", "github", "40");
  expect(result.current.options.some((o) => o.ref.kind === "pull")).toBe(false);
  expect(result.current.options.some((o) => o.ref.kind === "plugin_item")).toBe(true);
});

test("o pull request que o serviço também responde como item aparece uma vez só", async () => {
  vi.mocked(api.workItem).mockResolvedValue(item("7", "Arruma o login") as never);
  vi.mocked(api.workItems).mockResolvedValue([item("7", "Arruma o login")] as never);
  const { result } = open("7");
  await waitFor(() => expect(api.workItem).toHaveBeenCalled());
  await waitFor(() => expect(result.current.loading).toBe(false));
  expect(result.current.options.filter((o) => o.label === "#7 Arruma o login").map((o) => o.ref.kind)).toEqual(["pull"]);
});

test("fechado, o menu não pergunta a serviço nenhum", async () => {
  const { result } = open("", false);
  expect(result.current).toEqual({ options: [], loading: false });
  expect(api.providers).not.toHaveBeenCalled();
  expect(api.projectIntegrations).not.toHaveBeenCalled();
  expect(api.projectPulls).not.toHaveBeenCalled();
  expect(api.contextItems).not.toHaveBeenCalled();
});
