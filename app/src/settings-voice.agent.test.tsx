import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { VoiceInput } from "@/components/VoiceInput";
import { parseUserSettings } from "@/lib/user-settings";
import { searchSettings } from "@/lib/settings-registry";
import i18n from "@/lib/i18n";

beforeEach(() => i18n.changeLanguage("pt-BR"));

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

test("o ditado é opcional e aparece na busca por voz", () => {
  expect(parseUserSettings({}).voiceInput).toBe(false);
  expect(parseUserSettings({ voiceInput: true }).voiceInput).toBe(true);
  expect(searchSettings("voz", i18n.getFixedT("pt-BR")).map(item => item.id)).toContain("voiceInput");
});

function setup() {
  const stop = vi.fn();
  const track = { stop };
  const getUserMedia = vi.fn(async () => ({ getTracks: () => [track], getAudioTracks: () => [track] }));
  vi.stubGlobal("navigator", { mediaDevices: { getUserMedia } });
  const port = { postMessage: vi.fn(), onmessage: (_: { data: null }) => {} };
  vi.stubGlobal("AudioWorkletNode", class { port = port; });
  vi.stubGlobal("AudioContext", class {
    audioWorklet = { addModule: vi.fn() };
    resume = vi.fn();
    close = vi.fn();
    createMediaStreamSource = () => ({ connect: () => ({ connect: vi.fn() }) });
  });
  const terminate = vi.fn();
  let emit!: (type: string, text?: string) => Promise<void>;
  vi.stubGlobal("Worker", class {
    terminate = terminate;
    postMessage = vi.fn();
    onmessage!: (e: unknown) => Promise<void>;
    constructor() {
      emit = async (type, text) => { await act(() => this.onmessage({ data: { type, text } })); };
    }
  });
  const insert = vi.fn();
  const view = render(<VoiceInput insert={insert} />);
  fireEvent.click(screen.getByRole("button", { name: "Ditar em português" }));
  return { insert, emit, terminate, stop, getUserMedia, port, view };
}

test("a prévia fica fora do rascunho e só o resultado final entra uma vez", async () => {
  const { emit, insert, port, stop, terminate } = setup();
  await emit("ready");
  await emit("partial", "teste");
  expect(screen.getByRole("status").textContent).toBe("teste");
  expect(insert).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Parar e adicionar ao rascunho" }));
  expect(port.postMessage).toHaveBeenCalledWith("flush");
  port.onmessage({ data: null });
  expect(stop).toHaveBeenCalled();
  await emit("done", "Teste.");
  expect(insert).toHaveBeenCalledExactlyOnceWith("Teste.");
  expect(terminate).toHaveBeenCalled();
});

test("Esc e a saída da tarefa liberam o microfone e descartam resultados atrasados", async () => {
  for (const escape of [true, false]) {
    const { emit, insert, stop, view } = setup();
    await emit("ready");
    if (escape) fireEvent.keyDown(window, { key: "Escape" });
    else view.unmount();
    await emit("done", "Não inserir");
    expect(stop).toHaveBeenCalled();
    expect(insert).not.toHaveBeenCalled();
    view.unmount();
  }
});

test("permissão negada mantém o rascunho e permite tentar de novo", async () => {
  const { emit, getUserMedia, insert } = setup();
  getUserMedia.mockRejectedValueOnce(new Error());
  await emit("ready");
  expect(screen.getByRole("alert").textContent).toContain("Microfone indisponível");
  expect(insert).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "Ditar em português" })).toBeTruthy();
});

test("silêncio não altera a mensagem", async () => {
  const { emit, insert } = setup();
  await emit("ready");
  await emit("done", "");
  expect(screen.getByRole("alert").textContent).toContain("Nenhuma fala reconhecida");
  expect(insert).not.toHaveBeenCalled();
});
