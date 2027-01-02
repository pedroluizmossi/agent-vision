// A atualização do agent-vision: o aviso, o download pelo shell e a espera pelas tarefas (ADR 0062).
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type ReleaseList, type Task, type UpdateChannelInfo, type UpdateStatus } from "@/api";
import { Notifications } from "@/components/Notifications";
import { isNewer, justUpdated, updater, type UpdateSupport } from "@/lib/update";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const status: UpdateStatus = {
  enabled: true, current: "0.27.0", latest: "0.28.0", available: true, notes_url: "https://github.com/x/releases/tag/v0.28.0", checked_at: null, error: null,
};
const note = (version: string, notes: string) => ({ version, published_at: "2026-12-25T12:00:00Z", url: `https://github.com/x/releases/tag/v${version}`, notes });
const releases: ReleaseList = {
  enabled: true, error: null, releases: [note("0.28.0", "## Destaques\n\nTexto da nova"), note("0.27.0", "Texto da atual"), note("0.26.0", "")],
};
const deb: UpdateSupport = { version: "0.27.0", package: "deb", asks_password: true };
const running = { ...taskDefaults, id: "t1", agent: "claude_code", prompt: "p", cwd: "/p", status: "running" } as Task;

let answers: Record<string, () => unknown>;
let progress: ((event: { payload: unknown }) => void) | null;
const invoke = vi.fn(async (command: string) => answers[command]?.());

function desktop(support: UpdateSupport, embedded = true) {
  answers = {
    update_support: () => support, daemon_embedded: () => embedded, update_download: () => "0.28.0", update_install: () => undefined,
  };
  vi.stubGlobal("__TAURI__", {
    core: { invoke },
    event: { listen: async (event: string, fn: typeof progress) => {
      if (event === "av://update-progress") progress = fn;
      return () => {};
    } },
  });
}

let tasks: Task[];

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  invoke.mockClear();
  updater.reset();
  progress = null;
  tasks = [];
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => filter?.status === "queued" ? [] : tasks);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "update").mockResolvedValue(status);
  vi.spyOn(api, "releases").mockResolvedValue(releases);
  vi.spyOn(api, "health").mockResolvedValue({ ok: true, version: "0.27.0" });
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp() {
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/"] }))} />
    </QueryClientProvider>,
  );
}

const press = async (name: string) => fireEvent.click(await screen.findByRole("button", { name }));

test("compara as versões por número", () => {
  expect(isNewer("0.28.0", "0.27.9")).toBe(true);
  expect(isNewer("0.10.0", "0.9.0")).toBe(true);
  // O canal beta: beta → beta mais novo → a estável dele, e nunca de volta.
  expect(isNewer("0.34.2-beta.10", "0.34.2-beta.9") && isNewer("0.34.2", "0.34.2-beta.10") && isNewer("0.34.2-beta.1", "0.34.1")).toBe(true);
  expect(isNewer("0.34.2-beta.9", "0.34.2-beta.10") || isNewer("0.34.2-beta.10", "0.34.2") || isNewer("0.34.1", "0.34.2-beta.1")).toBe(false);
  expect(isNewer("0.34.2-beta.1", "0.34.2-beta.1") || isNewer("0.34.3-rc.1", "0.34.2") || isNewer("0.34.3-beta", "0.34.2")).toBe(false);
  expect(isNewer("0.27.0", "0.27.0") || isNewer("0.26.0", "0.27.0") || isNewer("lixo", "0.1.0") || isNewer("1.0.0", null)).toBe(false);
});

test("baixa, avisa o que para e instala só no clique", async () => {
  desktop(deb);
  tasks = [running];
  let finish: (version: string) => void = () => {};
  answers.update_download = () => new Promise((resolve) => { finish = resolve; });
  renderApp();
  await press("agent-vision 0.28.0 disponível");
  await screen.findByText("Você usa a 0.27.0.");
  await press("Baixar");
  await waitFor(() => expect(progress).not.toBeNull());
  act(() => progress!({ payload: { downloaded: 50_000_000, total: 200_000_000 } }));
  await screen.findByText(/50 MB de 200 MB/);
  act(() => finish("0.28.0"));
  await screen.findByText("1 tarefa em andamento será interrompida.");
  await screen.findByText("O sistema vai pedir a senha de administrador.");
  expect(invoke).not.toHaveBeenCalledWith("update_install");
  await press("Reiniciar e atualizar");
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("update_install"));
});

test("espera as tarefas terminarem, e a falha do daemon não conta como livre", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    desktop({ ...deb, package: "appimage", asks_password: false });
    tasks = [running];
    renderApp();
    await press("agent-vision 0.28.0 disponível");
    await press("Baixar");
    await press("Quando as tarefas terminarem");
    await screen.findByText(/A instalação começa sozinha/);
    vi.spyOn(api, "tasks").mockRejectedValue(new Error("fora do ar"));
    await act(() => vi.advanceTimersByTimeAsync(6000));
    expect(invoke).not.toHaveBeenCalledWith("update_install");
    vi.spyOn(api, "tasks").mockResolvedValue([]);
    await act(() => vi.advanceTimersByTimeAsync(6000));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("update_install"));
  } finally {
    vi.useRealTimers();
  }
});

test("a instalação que falha diz por que e deixa tentar de novo", async () => {
  desktop(deb);
  answers.update_install = () => Promise.reject("senha cancelada");
  renderApp();
  await press("agent-vision 0.28.0 disponível");
  await press("Baixar");
  await press("Reiniciar e atualizar");
  expect((await screen.findByRole("alert")).textContent).toContain("senha cancelada");
  await screen.findByRole("button", { name: "Reiniciar e atualizar" });
});

test("sem pacote o app abre a página da release, e o daemon separado se atualiza pela CLI", async () => {
  desktop({ ...deb, package: null }, false);
  renderApp();
  await press("agent-vision 0.28.0 disponível");
  await screen.findByText(/não foi instalado por um pacote/);
  await screen.findByText("av update --restart");
  expect(screen.queryByRole("button", { name: "Baixar" })).toBeNull();
  await press("Abrir a página da release");
  expect(invoke).toHaveBeenCalledWith("open_url", { url: status.notes_url });
});

test("o daemon do app segue rodando enquanto o app se atualiza, e troca de versão depois, sem a CLI", async () => {
  desktop({ ...deb, package: "appimage", asks_password: false }, false);
  vi.mocked(api.health).mockResolvedValue({ ok: true, version: "0.27.0", started_by: "app" });
  tasks = [running];
  const shutdown = vi.spyOn(api, "shutdown");
  renderApp();
  await press("agent-vision 0.28.0 disponível");
  await screen.findByText("Você usa a 0.27.0.");
  expect(screen.queryByText("av update --restart")).toBeNull();
  await press("Baixar");
  await screen.findByText(/continuam rodando enquanto o app reabre/);
  expect(screen.queryByText(/será interrompida/)).toBeNull();
  await press("Reiniciar e atualizar");
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("update_install"));
  expect(shutdown).not.toHaveBeenCalled();
});

test("no Windows, o daemon do app para antes do instalador, e volta se a instalação falhar", async () => {
  desktop({ ...deb, package: "nsis", asks_password: false }, false);
  let up = true;
  vi.mocked(api.health).mockImplementation(async () => {
    if (!up) throw new Error("parado");
    return { ok: true, version: "0.27.0", started_by: "app" };
  });
  tasks = [running];
  vi.spyOn(api, "shutdown").mockImplementation(async () => {
    up = false;
    return { ok: true };
  });
  const seen: boolean[] = [];
  answers.update_install = () => {
    seen.push(up);
    return Promise.reject("cancelado");
  };
  renderApp();
  await press("agent-vision 0.28.0 disponível");
  await press("Baixar");
  await screen.findByText("1 tarefa em andamento será interrompida.");
  await press("Reiniciar e atualizar");
  expect((await screen.findByRole("alert")).textContent).toContain("cancelado");
  expect(seen).toEqual([false]);
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("daemon_start"));
});

test("pular a versão esconde o aviso, e a procura desligada não pergunta nada", async () => {
  desktop(deb);
  renderApp();
  await press("agent-vision 0.28.0 disponível");
  await press("Pular esta versão");
  await waitFor(() => expect(screen.queryByRole("button", { name: "agent-vision 0.28.0 disponível" })).toBeNull());
  expect(localStorage.getItem("av.update.skipped")).toBe("0.28.0");
});

const stable: UpdateChannelInfo = { channel: "stable", locked: false, beta_supported: true };

async function channelSetting(info: UpdateChannelInfo) {
  vi.spyOn(api, "updateChannel").mockResolvedValue(info);
  renderApp();
  await press("Configurações");
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  fireEvent.click(within(dialog).getByRole("tab", { name: "Sistema" }));
  fireEvent.click(within(dialog).getByRole("tab", { name: "Atualizações" }));
  await within(dialog).findByRole("radio", { name: "Beta" });
  const row = dialog.querySelector<HTMLElement>('[data-setting="updateChannel"]')!;
  return { row, radio: (name: string) => within(row).getByRole("radio", { name }) };
}
const off = (element: HTMLElement) => element.matches(":disabled, [aria-disabled=true], [data-disabled]");

test("escolher Beta grava no daemon e procura de novo", async () => {
  desktop({ version: "0.28.0", package: "appimage", asks_password: false });
  const save = vi.spyOn(api, "saveUpdateChannel").mockResolvedValue({ ...stable, channel: "beta" });
  const { row, radio } = await channelSetting(stable);
  expect(radio("Estável").getAttribute("aria-checked") ?? String((radio("Estável") as HTMLInputElement).checked)).toBe("true");
  await waitFor(() => expect(api.update).toHaveBeenCalled());
  vi.mocked(api.update).mockClear().mockResolvedValue({ ...status, latest: "0.29.0-beta.3" });
  fireEvent.click(radio("Beta"));
  await within(row).findByText(/sem passar por todos os testes/);
  expect(save).toHaveBeenCalledWith("beta");
  await waitFor(() => expect(api.update).toHaveBeenCalled());
  await waitFor(() => expect(screen.getAllByText("0.29.0-beta.3").length).toBeGreaterThan(0));
});

test("Beta fica desligado num .deb, e o canal todo com AV_UPDATE_URL", async () => {
  desktop(deb);
  const first = await channelSetting(stable);
  await within(first.row).findByText(/só saem como AppImage/);
  expect([off(first.radio("Beta")), off(first.radio("Estável"))]).toEqual([true, false]);
  cleanup();
  const second = await channelSetting({ ...stable, locked: true });
  await within(second.row).findByText("Definido por AV_UPDATE_URL.");
  expect(off(second.radio("Estável"))).toBe(true);
});

test("no Windows, o Beta vale para o -setup.exe", async () => {
  desktop({ version: "0.28.0", package: "nsis", asks_password: false });
  const { radio } = await channelSetting(stable);
  expect(off(radio("Beta"))).toBe(false);
});

test("no Windows, o Beta fica desligado num .msi", async () => {
  desktop({ version: "0.28.0", package: "msi", asks_password: false });
  const { row, radio } = await channelSetting(stable);
  await within(row).findByText(/-setup\.exe, no Windows/);
  expect(off(radio("Beta"))).toBe(true);
});

test("um .deb não é avisado de uma beta que não consegue instalar", async () => {
  vi.spyOn(api, "update").mockResolvedValue({ ...status, available: false, latest: "0.29.0-beta.3" });
  desktop(deb);
  renderApp();
  await waitFor(() => expect(api.update).toHaveBeenCalled());
  await new Promise((resolve) => setTimeout(resolve, 200));
  expect(screen.queryByRole("button", { name: "agent-vision 0.29.0-beta.3 disponível" })).toBeNull();
});

test("com a procura desligada, ninguém consulta", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", updateCheck: false }));
  desktop(deb);
  renderApp();
  await screen.findByRole("navigation", { name: /./ }).catch(() => null);
  await new Promise((resolve) => setTimeout(resolve, 300));
  expect(api.update).not.toHaveBeenCalled();
});

const pending = "agent-vision 0.27.0: a 0.28.0 está disponível, ver as novidades";

test("o nome no cabeçalho abre as novidades, com as notas de cada versão", async () => {
  desktop(deb);
  renderApp();
  await press(pending);
  const dialog = await screen.findByRole("dialog", { name: "Novidades" });
  await within(dialog).findByText("Texto da nova");
  expect(within(dialog).getByText("Última publicada").nextElementSibling?.textContent).toBe("0.28.0");
  expect(within(dialog).getByRole("button", { name: /^0\.28\.0 nova/ })).toBeTruthy();
  fireEvent.click(within(dialog).getByRole("button", { name: /^0\.27\.0 em uso/ }));
  await within(dialog).findByText("Texto da atual");
  fireEvent.click(within(dialog).getByRole("button", { name: "Ver no GitHub" }));
  expect(invoke).toHaveBeenCalledWith("open_url", { url: "https://github.com/x/releases/tag/v0.27.0" });
  fireEvent.click(within(dialog).getByRole("button", { name: "Atualizar para a 0.28.0" }));
  await screen.findByRole("dialog", { name: "agent-vision 0.28.0" });
});

test("a versão pulada some do botão, mas o ponto e as novidades continuam oferecendo", async () => {
  localStorage.setItem("av.update.skipped", "0.28.0");
  desktop(deb);
  renderApp();
  const button = await screen.findByRole("button", { name: pending });
  expect(button.querySelector("[data-update-dot]")).not.toBeNull();
  expect(screen.queryByRole("button", { name: "agent-vision 0.28.0 disponível" })).toBeNull();
  fireEvent.click(button);
  await screen.findByRole("button", { name: "Atualizar para a 0.28.0" });
});

test("o diálogo mostra o que muda antes de baixar", async () => {
  desktop(deb);
  renderApp();
  await press("agent-vision 0.28.0 disponível");
  await within(await screen.findByRole("region", { name: "O que muda nesta versão" })).findByText("Texto da nova");
  await press("Ver as notas de todas as versões");
  await screen.findByRole("dialog", { name: "Novidades" });
});

test("sem as notas, as novidades dizem o motivo e levam ao GitHub", async () => {
  vi.spyOn(api, "releases").mockResolvedValue({ enabled: true, releases: [], error: "limite de consultas" });
  desktop(deb);
  renderApp();
  await press(pending);
  await screen.findByText("limite de consultas");
  await press("Ver no GitHub");
  expect(invoke).toHaveBeenCalledWith("open_url", { url: "https://github.com/pedroluizmossi/agent-vision/releases" });
});

test("avisa uma vez depois de atualizar, e nunca na primeira abertura", async () => {
  expect(justUpdated("0.27.0")).toBe(false);
  localStorage.setItem("av.update.seen", "0.26.0");
  expect(justUpdated("0.27.0")).toBe(true);
  expect(justUpdated("0.27.0")).toBe(false);
  expect(justUpdated("0.26.0")).toBe(false);
});

test("o aviso de depois de atualizar leva às novidades, e a preferência o desliga", async () => {
  localStorage.setItem("av.update.seen", "0.0.1");
  desktop(deb);
  renderApp();
  render(<Notifications />);
  await press("Ver o que mudou");
  await screen.findByRole("dialog", { name: "Novidades" });
  cleanup();
  toast.dismiss();
  localStorage.setItem("av.update.seen", "0.0.1");
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", updateNews: false }));
  renderApp();
  render(<Notifications />);
  await waitFor(() => expect(localStorage.getItem("av.update.seen")).not.toBe("0.0.1"));
  expect(screen.queryByRole("button", { name: "Ver o que mudou" })).toBeNull();
});

test("avisa quando o app e o daemon estão em versões diferentes", async () => {
  vi.spyOn(api, "health").mockResolvedValue({ ok: true, version: "0.26.0" });
  desktop(deb, false);
  renderApp();
  await screen.findByText(/O app está na 0\.27\.0 e o daemon na 0\.26\.0/);
  await press("Dispensar aviso");
  expect(screen.queryByText(/o daemon na 0\.26\.0/)).toBeNull();
});

test("a versão fica no rodapé das configurações e leva às novidades", async () => {
  desktop(deb);
  renderApp();
  await press("Configurações");
  await press("agent-vision 0.27.0 0.28.0 disponível");
  await screen.findByRole("dialog", { name: "Novidades" });
});

test("o aviso de andamento que falha não deixa o download preso", async () => {
  desktop(deb);
  (window as unknown as { __TAURI__: { event: { listen: unknown } } }).__TAURI__.event.listen = async () => { throw new Error("sem eventos"); };
  await updater.download();
  expect(updater.get()).toMatchObject({ phase: "idle", error: "sem eventos" });
  updater.reset();
});
