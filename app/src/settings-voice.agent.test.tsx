import { useState } from "react";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { VoiceInput } from "@/components/VoiceInput";
import { api, type Project, type Task } from "@/api";
import { configureShortcuts, useShortcutDispatcher } from "@/lib/actions";
import "@/lib/app-actions";
import { parseUserSettings } from "@/lib/user-settings";
import { searchSettings } from "@/lib/settings-registry";
import i18n from "@/lib/i18n";

beforeEach(() => {
  localStorage.clear();
  configureShortcuts({ keymap: {}, enabled: true });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "projectFileIndex").mockResolvedValue({ files: [], truncated: false });
  return void i18n.changeLanguage("pt-BR");
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("o ditado é opcional e aparece na busca por voz", () => {
  expect(parseUserSettings({}).voiceInput).toBe(false);
  expect(parseUserSettings({ voiceInput: true }).voiceInput).toBe(true);
  expect(searchSettings("voz", i18n.getFixedT("pt-BR")).map(item => item.id)).toContain("voiceInput");
});

const task = { id: "t", cwd: "/projeto", status: "completed", worktree: { branch: "fix/login-do-agent", state: "active" } } as Task;
const project = { id: "p", name: "agent-vision", path: "/projeto" } as Project;
const loud = () => new Float32Array(1600).fill(0.1).buffer;
const silent = () => new Float32Array(1600).buffer;

/** Microfone, áudio e reconhecedor de mentira: os testes dizem o que cada um manda. */
function devices() {
  const stop = vi.fn();
  const track = { stop, onended: null as null | (() => void) };
  const getUserMedia = vi.fn(async (_: MediaStreamConstraints) => ({ getTracks: () => [track], getAudioTracks: () => [track] }));
  vi.stubGlobal("navigator", { userAgent: "", mediaDevices: { getUserMedia, enumerateDevices: async () => [] } });
  const port = { postMessage: vi.fn(), onmessage: (_: { data: ArrayBuffer | null }) => {} };
  vi.stubGlobal("AudioWorkletNode", class { port = port; connect = vi.fn(); });
  vi.stubGlobal("AudioContext", class {
    audioWorklet = { addModule: vi.fn() };
    resume = vi.fn();
    close = vi.fn();
    createMediaStreamSource = () => ({ connect: () => ({ connect: vi.fn() }) });
  });
  const terminate = vi.fn();
  const sent = vi.fn();
  let worker: { onmessage: (e: unknown) => void };
  vi.stubGlobal("Worker", class {
    onmessage = () => {};
    terminate = terminate;
    postMessage = sent;
    constructor() { worker = this; }
  });
  return {
    stop, track, getUserMedia, port, terminate, sent,
    emit: (type: string, text?: string) => act(async () => worker.onmessage({ data: { type, text } })),
    chunk: (data: ArrayBuffer | null) => act(async () => port.onmessage({ data })),
  };
}

function Conversation({ insert, boxed = true }: { insert: (text: string) => void; boxed?: boolean }) {
  useShortcutDispatcher();
  const [buttons, setButtons] = useState<HTMLElement | null>(null);
  return (
    <form>
      <VoiceInput task={task} project={project} insert={insert} buttons={buttons} />
      {boxed && <><span ref={setButtons} /><textarea aria-label="Mensagem" /></>}
    </form>
  );
}

function setup() {
  const fake = devices();
  const insert = vi.fn();
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const ui = (boxed: boolean) => <QueryClientProvider client={client}><Conversation insert={insert} boxed={boxed} /></QueryClientProvider>;
  const view = render(ui(true));
  return { ...fake, insert, view, showBox: (boxed: boolean) => view.rerender(ui(boxed)) };
}

const start = () => act(async () => { fireEvent.click(screen.getByRole("button", { name: "Ditar · Português" })); });
const shortcut = (type: "keyDown" | "keyUp", extra = {}) => act(async () => {
  fireEvent[type](screen.getByRole("textbox"), { key: " ", code: "Space", ctrlKey: true, shiftKey: true, ...extra });
});
const finishButton = () => screen.getAllByRole("button", { name: "Parar e adicionar ao rascunho" }).at(-1)!;

test("o que é dito antes de o modelo carregar chega ao reconhecedor", async () => {
  const { chunk, sent, emit, insert } = setup();
  await start();
  expect(screen.getByRole("status").textContent).toBe("Gravando. Carregando o reconhecimento de fala…");
  const early = loud();
  await chunk(early);
  expect(sent).toHaveBeenLastCalledWith(early, [early]);
  await emit("ready");
  expect(screen.getByRole("status").textContent).toBe("Ouvindo…");
  await emit("done", "Desde o começo.");
  expect(insert).toHaveBeenCalledExactlyOnceWith("Desde o começo.");
});

test("a prévia fica fora do rascunho e só o resultado final entra uma vez", async () => {
  const { emit, insert, port, chunk, stop, terminate } = setup();
  await start();
  await emit("ready");
  await emit("partial", "teste");
  expect(screen.getByRole("status").textContent).toBe("teste");
  expect(insert).not.toHaveBeenCalled();
  fireEvent.click(finishButton());
  expect(port.postMessage).toHaveBeenCalledWith("flush");
  await chunk(null);
  expect(stop).toHaveBeenCalled();
  await emit("done", "Teste.");
  expect(insert).toHaveBeenCalledExactlyOnceWith("Teste.");
  expect(terminate).toHaveBeenCalled();
});

test("o reconhecedor recebe o projeto e a branch da conversa", async () => {
  const { sent } = setup();
  await start();
  expect(sent.mock.calls[0][0]).toMatchObject({ language: "pt", context: { project: "agent vision", branch: "fix login do agent" } });
});

test("Esc no campo e a saída da tarefa liberam o microfone e descartam o ditado", async () => {
  for (const escape of [true, false]) {
    const { emit, insert, stop, view } = setup();
    await start();
    await emit("ready");
    if (escape) fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });
    else view.unmount();
    await emit("done", "Não inserir");
    expect(stop).toHaveBeenCalled();
    expect(insert).not.toHaveBeenCalled();
    view.unmount();
  }
});

test("um pedido de permissão no lugar do campo não interrompe a fala", async () => {
  const { emit, insert, stop, showBox } = setup();
  await start();
  await emit("ready");
  showBox(false);
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(stop).not.toHaveBeenCalled();
  expect(finishButton()).toBeTruthy();
  await emit("done", "Continua aqui.");
  expect(insert).toHaveBeenCalledWith("Continua aqui.");
});

test("permissão negada mantém o rascunho e permite tentar de novo", async () => {
  const { getUserMedia, insert } = setup();
  getUserMedia.mockRejectedValueOnce(new Error());
  await start();
  expect(screen.getByRole("alert").textContent).toContain("Microfone indisponível");
  expect(insert).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "Ditar · Português" })).toBeTruthy();
});

test("o microfone escolhido que foi desconectado dá lugar ao do sistema", async () => {
  localStorage.setItem("av.voice.device", JSON.stringify("usb"));
  const { getUserMedia } = setup();
  getUserMedia.mockRejectedValueOnce(Object.assign(new Error(), { name: "OverconstrainedError" }));
  await start();
  expect(getUserMedia).toHaveBeenCalledTimes(2);
  expect(getUserMedia.mock.calls[0][0]).toMatchObject({ audio: { deviceId: { exact: "usb" } } });
  expect(getUserMedia.mock.calls[1][0].audio).not.toHaveProperty("deviceId");
  expect(finishButton()).toBeTruthy();
});

test("silêncio não altera a mensagem", async () => {
  const { emit, insert } = setup();
  await start();
  await emit("ready");
  await emit("done", "");
  expect(screen.getByRole("alert").textContent).toContain("Nenhuma fala reconhecida");
  expect(insert).not.toHaveBeenCalled();
});

test("um minuto sem palavra nova para o ditado e guarda o que foi dito", async () => {
  vi.useFakeTimers();
  const { emit, insert, port } = setup();
  await start();
  await emit("ready");
  await act(() => vi.advanceTimersByTimeAsync(50_000));
  await emit("partial", "Ainda falando");
  await act(() => vi.advanceTimersByTimeAsync(50_000));
  expect(port.postMessage).not.toHaveBeenCalled();
  await act(() => vi.advanceTimersByTimeAsync(10_000));
  expect(port.postMessage).toHaveBeenCalledWith("flush");
  await emit("done", "Ainda falando.");
  expect(insert).toHaveBeenCalledWith("Ainda falando.");
  expect(screen.getByRole("alert").textContent).toContain("um minuto sem fala");
});

test("o download demorado do modelo não conta como silêncio", async () => {
  vi.useFakeTimers();
  const { port } = setup();
  await start();
  await act(() => vi.advanceTimersByTimeAsync(120_000));
  expect(port.postMessage).not.toHaveBeenCalled();
});

test("avisa do microfone mudo depois de 5 s em zero, e o aviso some com o som", async () => {
  const { chunk, emit } = setup();
  await start();
  await emit("ready");
  for (let i = 0; i < 49; i++) await chunk(silent());
  expect(screen.getByRole("status").textContent).toBe("Ouvindo…");
  await chunk(silent());
  expect(screen.getByRole("status").textContent).toContain("Confira se ele está mudo");
  await chunk(loud());
  expect(screen.getByRole("status").textContent).toBe("Ouvindo…");
});

test("um toque no atalho começa e o seguinte conclui, sem contar a repetição da tecla", async () => {
  const { port } = setup();
  await shortcut("keyDown");
  await shortcut("keyDown", { repeat: true });
  await shortcut("keyUp");
  expect(port.postMessage).not.toHaveBeenCalled();
  await shortcut("keyDown");
  expect(port.postMessage).toHaveBeenCalledWith("flush");
});

test("segurar o atalho grava até soltar", async () => {
  const now = vi.spyOn(performance, "now").mockReturnValue(1000);
  const { port } = setup();
  await shortcut("keyDown");
  now.mockReturnValue(2000);
  await shortcut("keyUp");
  expect(port.postMessage).toHaveBeenCalledWith("flush");
});

test("esconder a janela para de gravar e mantém o que foi dito", async () => {
  const { emit, insert, port } = setup();
  await start();
  await emit("ready");
  vi.spyOn(document, "hidden", "get").mockReturnValue(true);
  document.dispatchEvent(new Event("visibilitychange"));
  expect(port.postMessage).toHaveBeenCalledWith("flush");
  await emit("done", "Guardado.");
  expect(insert).toHaveBeenCalledWith("Guardado.");
});
