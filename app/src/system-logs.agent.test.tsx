import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type LogsPage } from "@/api";
import { DiagnosticsExport } from "@/components/settings/system/SystemDiagnostics";
import { LogsSection } from "@/components/settings/system/SystemLogs";
import i18n from "@/lib/i18n";
import { systemInfoDefaults } from "@/test/fixtures";
import { renderApp, resetSettingsTest, setupDaemon } from "@/test/settings-app";

const page: LogsPage = {
  dir: "/home/ana/.local/share/agent-vision/logs",
  file: null,
  files: [{ name: "app", bytes: 2_000_000, modified_at: "2026-12-31T15:00:00Z" }, { name: "cef", bytes: 900, modified_at: null }],
  entries: [
    { at: "2026-12-31T15:00:00Z", level: "info", target: "av_daemon", text: "agent-vision daemon ouvindo", count: 1 },
    { at: "2026-12-31T15:01:00Z", level: "warn", target: "av_core::manager::runner", text: "a tarefa falhou: sem rede em /home/ana/projeto", count: 3 },
  ],
};

beforeEach(() => void i18n.changeLanguage("pt-BR"));
afterEach(() => {
  delete (window as Window & { __TAURI__?: unknown }).__TAURI__;
  resetSettingsTest();
});

function show(node: React.ReactNode) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={client}>{node}</QueryClientProvider>);
}

test("mostra os registros do mais novo para o mais antigo e pede de novo ao filtrar", async () => {
  const logs = vi.spyOn(api, "logs").mockResolvedValue(page);
  show(<LogsSection info={{ ...systemInfoDefaults, log_filter: "info", log_max_mb: 5 }} active />);
  const list = await screen.findByRole("list", { name: "Logs" });
  const lines = within(list).getAllByRole("listitem").map((li) => li.textContent);
  expect(lines[0]).toMatch(/AVISO 3 vezes a tarefa falhou/);
  expect(lines[1]).toMatch(/INFO agent-vision daemon ouvindo/);
  expect(screen.getByText("5 MB por arquivo, com 3 arquivos guardados")).toBeTruthy();
  expect(logs).toHaveBeenLastCalledWith({ file: undefined, level: "warn", q: "" });

  fireEvent.change(screen.getByRole("searchbox", { name: "Buscar no log" }), { target: { value: "rede" } });
  await waitFor(() => expect(logs).toHaveBeenLastCalledWith({ file: undefined, level: "warn", q: "rede" }));
});

test("se a releitura falha, o que já foi lido continua na tela", async () => {
  const logs = vi.spyOn(api, "logs").mockResolvedValueOnce(page).mockRejectedValue(new Error("o daemon caiu"));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><LogsSection info={systemInfoDefaults} active /></QueryClientProvider>);
  await screen.findByText(/a tarefa falhou/);
  const line = screen.getByText(/a tarefa falhou/);
  await client.refetchQueries({ queryKey: ["logs"] });
  expect(await screen.findByRole("alert")).toHaveProperty("textContent", "o daemon caiu");
  expect(logs).toHaveBeenCalledTimes(2);
  // A mesma linha, e não outra igual: a seleção de texto não se perde.
  expect(screen.getByText(/a tarefa falhou/)).toBe(line);
});

test("o arquivo escolhido vale no lugar dos dois juntos", async () => {
  const logs = vi.spyOn(api, "logs").mockResolvedValue(page);
  show(<LogsSection info={systemInfoDefaults} active />);
  await screen.findByText(/a tarefa falhou/);
  const picker = screen.getByRole("combobox", { name: "Arquivo" });
  expect(picker.textContent).toContain("App e daemon");
  fireEvent.click(picker);
  fireEvent.click(await screen.findByRole("option", { name: /Chromium/ }));
  await waitFor(() => expect(logs).toHaveBeenLastCalledWith({ file: "cef", level: "warn", q: "" }));
});

test("fechada, a seção não lê o arquivo", () => {
  const logs = vi.spyOn(api, "logs").mockResolvedValue(page);
  show(<LogsSection info={systemInfoDefaults} active={false} />);
  expect(logs).not.toHaveBeenCalled();
});

test("abrir a pasta é só do app desktop", async () => {
  vi.spyOn(api, "logs").mockResolvedValue({ ...page, entries: [] });
  const { unmount } = show(<LogsSection info={systemInfoDefaults} active />);
  expect(await screen.findByText("Nada registrado com esses filtros.")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Abrir pasta dos logs" })).toBeNull();
  unmount();

  const invoke = vi.fn(async () => undefined);
  (window as Window & { __TAURI__?: unknown }).__TAURI__ = { core: { invoke } };
  show(<LogsSection info={systemInfoDefaults} active />);
  fireEvent.click(await screen.findByRole("button", { name: "Abrir pasta dos logs" }));
  expect(invoke).toHaveBeenCalledWith("open_logs");
});

test("com o daemon fora do ar, o aviso do topo abre a pasta dos logs", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  // A primeira conexão abre e cai: antes dela, o app ainda espera o daemon abrir.
  let opened = false;
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onclose?: () => void;
    constructor() {
      queueMicrotask(() => {
        if (!opened) this.onopen?.();
        opened = true;
        this.onclose?.();
      });
    }
    send() {}
    close() {}
  });
  const invoke = vi.fn(async () => undefined);
  (window as Window & { __TAURI__?: unknown }).__TAURI__ = { core: { invoke } };
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Abrir pasta dos logs" }, { timeout: 10_000 }));
  expect(invoke).toHaveBeenCalledWith("open_logs");
});

const input = () => ({
  system: { ...systemInfoDefaults, home: "/home/ana" }, connection: { state: "healthy" as const, stale: false }, problems: [], agents: [], now: new Date("2026-12-31T16:00:00Z"),
});

test("o diagnóstico leva os últimos erros do app e do daemon, sem a pasta do usuário", async () => {
  vi.spyOn(api, "diagnostics").mockRejectedValue(new Error("sem uso"));
  const logs = vi.spyOn(api, "logs").mockResolvedValue({ ...page, entries: page.entries.slice(1) });
  show(<DiagnosticsExport input={input} />);
  fireEvent.click(screen.getByRole("button", { name: "Diagnóstico" }));
  const report = (await screen.findByText(/# agent-vision diagnostics/)).textContent!;
  expect(report).toContain("## log (last errors and warnings)\n2026-12-31T15:01:00Z WARN (3x) av_core::manager::runner: a tarefa falhou: sem rede em ~/projeto");
  expect(logs).toHaveBeenCalledWith({ level: "warn", limit: 40 });
});

test("sem os logs, o diagnóstico sai e avisa", async () => {
  vi.spyOn(api, "diagnostics").mockRejectedValue(new Error("sem uso"));
  vi.spyOn(api, "logs").mockRejectedValue(new Error("404"));
  show(<DiagnosticsExport input={input} />);
  fireEvent.click(screen.getByRole("button", { name: "Diagnóstico" }));
  expect((await screen.findByText(/# agent-vision diagnostics/)).textContent).not.toContain("## log");
  expect(screen.getByText("Os logs ficaram de fora: 404")).toBeTruthy();
});
