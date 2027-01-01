import { useRef, useState } from "react";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { VoiceInput } from "@/components/VoiceInput";
import { api, type Project, type Provider, type Task } from "@/api";
import { configureShortcuts, useShortcutDispatcher } from "@/lib/actions";
import "@/lib/app-actions";
import { UserSettingsContext } from "@/lib/settings-context";
import { DEFAULT_SETTINGS, parseUserSettings } from "@/lib/user-settings";
import { searchSettings } from "@/lib/settings-registry";
import i18n from "@/lib/i18n";

beforeEach(() => {
  localStorage.clear();
  configureShortcuts({ keymap: {}, enabled: true });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "providers").mockResolvedValue([]);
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
function devices(listed: Pick<MediaDeviceInfo, "kind" | "deviceId" | "label">[] = []) {
  const stop = vi.fn();
  const track = { stop, onended: null as null | (() => void) };
  const getUserMedia = vi.fn(async (_: MediaStreamConstraints) => ({ getTracks: () => [track], getAudioTracks: () => [track] }));
  vi.stubGlobal("navigator", { userAgent: "", mediaDevices: { getUserMedia, enumerateDevices: async () => listed } });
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

function Conversation({ initial = "", boxed = true, onStopRef }: { initial?: string; boxed?: boolean; onStopRef?: (stop: (() => void) | null) => void }) {
  useShortcutDispatcher();
  const [buttons, setButtons] = useState<HTMLElement | null>(null);
  const [text, setText] = useState(initial);
  const stopRef = useRef<(() => void) | null>(null);
  return (
    <form onSubmit={(e) => { e.preventDefault(); onStopRef?.(stopRef.current); stopRef.current?.(); setText(""); }}>
      <VoiceInput task={task} project={project} text={text} setText={setText} buttons={buttons} stopRef={stopRef} />
      {boxed && <><span ref={setButtons} /><textarea aria-label="Mensagem" value={text} onChange={(e) => setText(e.target.value)} /></>}
    </form>
  );
}

function setup(voiceModel = "", listed: Pick<MediaDeviceInfo, "kind" | "deviceId" | "label">[] = [], initial = "") {
  const fake = devices(listed);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const ui = (boxed: boolean) => (
    <QueryClientProvider client={client}>
      <UserSettingsContext value={{ ...DEFAULT_SETTINGS, voiceModel }}><Conversation initial={initial} boxed={boxed} /></UserSettingsContext>
    </QueryClientProvider>
  );
  const view = render(ui(true));
  const field = () => screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Mensagem" });
  return { ...fake, field, view, showBox: (boxed: boolean) => view.rerender(ui(boxed)) };
}

const start = () => act(async () => { fireEvent.click(screen.getByRole("button", { name: "Ditar · Português" })); });
const shortcut = (type: "keyDown" | "keyUp", extra = {}) => act(async () => {
  fireEvent[type](screen.getByRole("textbox"), { key: " ", code: "Space", ctrlKey: true, shiftKey: true, ...extra });
});
const finishButton = () => screen.getAllByRole("button", { name: "Concluir ditado" }).at(-1)!;

test("o que é dito antes de o modelo carregar chega ao reconhecedor", async () => {
  const { chunk, sent, emit, field } = setup();
  await start();
  expect(screen.getByRole("status").textContent).toBe("Gravando. Carregando o reconhecimento de fala…");
  const early = loud();
  await chunk(early);
  expect(sent).toHaveBeenLastCalledWith(early, [early]);
  await emit("ready");
  expect(screen.getByRole("status").textContent).toBe("Ouvindo…");
  await emit("done", "Desde o começo.");
  expect(field().value).toBe("Desde o começo.");
});

test("o texto entra ao vivo na caixa de texto e é substituído uma única vez ao concluir", async () => {
  const { emit, field, port, chunk, stop, terminate } = setup("", [], "Antes.");
  await start();
  await emit("ready");
  await emit("partial", "teste");
  expect(field().value).toBe("Antes.\n\nteste");
  expect(screen.getByRole("status").textContent).toBe("Ouvindo…");
  await emit("partial", "teste ao vivo");
  expect(field().value).toBe("Antes.\n\nteste ao vivo");
  fireEvent.click(finishButton());
  expect(port.postMessage).toHaveBeenCalledWith("flush");
  await chunk(null);
  expect(stop).toHaveBeenCalled();
  await emit("done", "Teste ao vivo.");
  expect(field().value).toBe("Antes.\n\nTeste ao vivo.");
  expect(terminate).toHaveBeenCalled();
});

test("o reconhecedor recebe o projeto e a branch da conversa", async () => {
  const { sent } = setup();
  await start();
  expect(sent.mock.calls[0][0]).toMatchObject({ language: "pt", context: { project: "agent vision", branch: "fix login do agent" } });
});

test("Esc no campo e a saída da tarefa liberam o microfone e descartam o texto parcial", async () => {
  for (const escape of [true, false]) {
    const { emit, field, stop, view } = setup("", [], "Rascunho");
    await start();
    await emit("ready");
    await emit("partial", "parcial descartado");
    expect(field().value).toBe("Rascunho\n\nparcial descartado");
    if (escape) {
      fireEvent.keyDown(field(), { key: "Escape" });
      expect(field().value).toBe("Rascunho");
    } else {
      view.unmount();
    }
    await emit("done", "Não inserir");
    expect(stop).toHaveBeenCalled();
    if (escape) expect(field().value).toBe("Rascunho");
    view.unmount();
  }
});

test("enviar a mensagem no meio do ditado encerra o microfone sem recolocar o texto na caixa", async () => {
  const { emit, field, stop } = setup();
  await start();
  await emit("ready");
  await emit("partial", "corrige o login");
  expect(field().value).toBe("corrige o login");
  fireEvent.submit(field().closest("form")!);
  expect(stop).toHaveBeenCalled();
  expect(field().value).toBe("");
  await emit("partial", "sobra depois");
  expect(field().value).toBe("");
});

test("um pedido de permissão no lugar do campo não interrompe a fala e mostra a prévia na barra", async () => {
  const { emit, field, stop, showBox } = setup();
  await start();
  await emit("ready");
  showBox(false);
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(stop).not.toHaveBeenCalled();
  expect(finishButton()).toBeTruthy();
  await emit("partial", "falando fora da caixa");
  expect(screen.getByRole("status").textContent).toBe("falando fora da caixa");
  await emit("done", "Continua aqui.");
  showBox(true);
  expect(field().value).toBe("Continua aqui.");
});

test("permissão negada mantém o rascunho e permite tentar de novo", async () => {
  const { getUserMedia, field } = setup("", [], "Mantido");
  getUserMedia.mockRejectedValueOnce(new Error());
  await start();
  expect(screen.getByRole("alert").textContent).toContain("Microfone indisponível");
  expect(field().value).toBe("Mantido");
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
  const { emit, field } = setup("", [], "Já escrito");
  await start();
  await emit("ready");
  await emit("done", "");
  expect(screen.getByRole("alert").textContent).toContain("Nenhuma fala reconhecida");
  expect(field().value).toBe("Já escrito");
});

test("um minuto sem palavra nova para o ditado e guarda o que foi dito", async () => {
  vi.useFakeTimers();
  const { emit, field, port } = setup();
  await start();
  await emit("ready");
  await act(() => vi.advanceTimersByTimeAsync(50_000));
  await emit("partial", "Ainda falando");
  expect(field().value).toBe("Ainda falando");
  await act(() => vi.advanceTimersByTimeAsync(50_000));
  expect(port.postMessage).not.toHaveBeenCalled();
  await act(() => vi.advanceTimersByTimeAsync(10_000));
  expect(port.postMessage).toHaveBeenCalledWith("flush");
  await emit("done", "Ainda falando.");
  expect(field().value).toBe("Ainda falando.");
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
  const { emit, field, port } = setup();
  await start();
  await emit("ready");
  vi.spyOn(document, "hidden", "get").mockReturnValue(true);
  document.dispatchEvent(new Event("visibilitychange"));
  expect(port.postMessage).toHaveBeenCalledWith("flush");
  await emit("done", "Guardado.");
  expect(field().value).toBe("Guardado.");
});

/** Um plugin ligado que reconhece fala, e o WebSocket do daemon. */
function plugin(streaming: boolean) {
  const provider = { id: "whisper", label: "Whisper", enabled: true, capabilities: ["speech"], speech: { streaming, models: [{ id: "large", label: "Large" }] } };
  vi.spyOn(api, "providers").mockResolvedValue([provider as Provider]);
  const sent: unknown[] = [];
  const close = vi.fn();
  let socket: { readyState: number; onopen: () => void; onclose: (() => void) | null; onmessage: (e: { data: string }) => void };
  vi.stubGlobal("WebSocket", class {
    static CONNECTING = 0;
    static OPEN = 1;
    readyState = 0;
    onopen = () => {};
    onclose = () => {};
    onmessage = () => {};
    send = (message: unknown) => sent.push(message);
    close = close;
    constructor() { socket = this; }
  });
  return {
    sent, close,
    open: () => act(async () => { socket.readyState = 1; socket.onopen(); }),
    say: (message: object) => act(async () => socket.onmessage({ data: JSON.stringify(message) })),
    drop: () => act(async () => socket.onclose?.()),
  };
}

test("o modelo de um plugin recebe o pedido e o áudio em 16 bits, também o de antes de conectar", async () => {
  const { sent, open, say, close } = plugin(true);
  const { chunk, field } = setup("whisper/large");
  await start();
  await chunk(new Float32Array([0, 1, -1]).buffer);
  expect(sent).toEqual([]);
  await open();
  expect(JSON.parse(sent[0] as string)).toMatchObject({ provider: "whisper", model: "large", language: "pt", project: "p", branch: "fix/login-do-agent" });
  expect([...new Int16Array(sent[1] as ArrayBuffer)]).toEqual([0, 32_767, -32_767]);
  await say({ type: "ready" });
  await say({ type: "partial", text: "abra o" });
  expect(field().value).toBe("abra o");
  fireEvent.click(finishButton());
  await chunk(null);
  expect(sent.at(-1)).toBe('{"type":"finish"}');
  await say({ type: "done", text: "Abra o cargo toml.", limit: false });
  expect(field().value).toBe("Abra o Cargo.toml.");
  expect(close).toHaveBeenCalled();
});

test("a falha do plugin mostra o motivo dele e guarda o que já foi ouvido", async () => {
  const { open, say, drop } = plugin(true);
  const { field } = setup("whisper/large");
  await start();
  await open();
  await say({ type: "error", message: "Whisper: a chave não vale" });
  expect(screen.getByRole("alert").textContent).toBe("Whisper: a chave não vale");
  expect(field().value).toBe("");
  await start();
  await open();
  await say({ type: "partial", text: "primeira parte" });
  expect(field().value).toBe("primeira parte");
  await drop();
  expect(screen.getByRole("alert").textContent).toContain("O plugin parou de responder");
  expect(field().value).toBe("primeira parte");
});

test("sem prévia, quem ainda fala não é parado, e o ruído constante não conta como fala", async () => {
  vi.useFakeTimers();
  const { open, say } = plugin(false);
  const { chunk, port } = setup("whisper/large");
  await act(() => vi.advanceTimersByTimeAsync(0));
  await start();
  await open();
  await say({ type: "ready" });
  expect(screen.getByRole("status").textContent).toBe("Ouvindo… O texto aparece quando você parar.");
  const noise = () => new Float32Array(1600).fill(0.012).buffer;
  await chunk(noise());
  await act(() => vi.advanceTimersByTimeAsync(50_000));
  await chunk(loud());
  await act(() => vi.advanceTimersByTimeAsync(50_000));
  await chunk(noise());
  expect(port.postMessage).not.toHaveBeenCalled();
  await act(() => vi.advanceTimersByTimeAsync(10_000));
  expect(port.postMessage).toHaveBeenCalledWith("flush");
});

test("o modelo se escolhe nas opções de voz, e a tela diz para onde vai a voz", async () => {
  plugin(false);
  setup("whisper/large");
  fireEvent.click(await screen.findByRole("button", { name: "Opções de voz" }));
  expect(await screen.findByText(/vão para o plugin Whisper/)).toBeTruthy();
  expect(screen.getByRole("combobox", { name: "Modelo do ditado" }).textContent).toContain("Whisper · Large");
});

test("o seletor de microfone agrupa variantes ALSA e esconde saídas", async () => {
  setup("", [
    { kind: "audioinput", deviceId: "default", label: "Default" },
    { kind: "audioinput", deviceId: "communications", label: "Communications - Yamaha AG03MK2" },
    { kind: "audioinput", deviceId: "hw", label: "Yamaha AG03MK2, USB Audio-Direct hardware device without any conversions" },
    { kind: "audioinput", deviceId: "sysdefault", label: "Yamaha AG03MK2, USB Audio-Default Audio Device" },
    { kind: "audioinput", deviceId: "usbstream", label: "HDA NVidia-USB Stream Output" },
  ]);
  fireEvent.click(await screen.findByRole("button", { name: "Opções de voz" }));
  fireEvent.click(await screen.findByRole("combobox", { name: "Microfone" }));
  const options = (await screen.findAllByRole("option")).map(item => item.textContent);
  expect(options).toEqual(["Padrão do sistema", "Yamaha AG03MK2, USB Audio"]);
});

test("a preferência do modelo só guarda provedor e modelo", () => {
  expect(parseUserSettings({}).voiceModel).toBe("");
  expect(parseUserSettings({ voiceModel: "whisper/large-v3" }).voiceModel).toBe("whisper/large-v3");
  expect(parseUserSettings({ voiceModel: "qualquer coisa" }).voiceModel).toBe("");
});
