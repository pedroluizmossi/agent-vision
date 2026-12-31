import { expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { normalizeVoice, refineVoice } from "./text";
import { speak, spokenExcerpt } from "./speech";

test("a grafia do projeto tem prioridade e não altera trechos de outras palavras", () => {
  expect(normalizeVoice("Abra cargo toml e voice input tsx no git hub", "git hub = GitHub Enterprise", ["app/Voice.Input.tsx"], false))
    .toBe("Abra Cargo.toml e Voice.Input.tsx no GitHub Enterprise");
  expect(normalizeVoice("mygithub e C++", "c++ = C Plus Plus", [], false)).toBe("mygithub e C Plus Plus");
});

test("só remove hesitações e palavras repetidas quando solicitado", () => {
  expect(normalizeVoice("Hmm, teste teste isto", "", [], true)).toBe("teste isto");
  expect(normalizeVoice("Hmm, teste teste isto", "", [], false)).toBe("Hmm, teste teste isto");
});

test("o trecho falado omite URLs e blocos de código", () => {
  expect(spokenExcerpt("Confira [o PR](https://example.org).\n```rs\nfn main() {}\n```")).toBe("Confira o PR.");
  expect(spokenExcerpt("Uma frase. ".repeat(100)).length).toBeLessThanOrEqual(451);
});

test("a revisão usa uma tarefa separada somente leitura com o mesmo agent", async () => {
  vi.useFakeTimers();
  try {
    const task = { id: "original", agent: "codex", cwd: "/projeto", model: null, prompt: "original" } as Task;
    const review = { ...task, id: "revisao", status: "completed" as const };
    const submit = vi.spyOn(api, "submit").mockResolvedValue(review);
    vi.spyOn(api, "task").mockResolvedValue(review);
    vi.spyOn(api, "events").mockResolvedValue([
      { type: "message", task_id: review.id, seq: 1, ts: new Date().toISOString(), text: "Rode os testes." },
    ]);
    const pending = refineVoice(task, "rode os testes", new AbortController().signal);
    await vi.advanceTimersByTimeAsync(1600);
    expect(await pending).toBe("Rode os testes.");
    expect(submit).toHaveBeenCalledWith(expect.objectContaining({
      agent: "codex", autonomy: "read_only", prompt: expect.stringContaining("rode os testes"),
    }));
  } finally {
    vi.restoreAllMocks();
    vi.useRealTimers();
  }
});

test("a leitura nunca usa uma voz remota e respeita o idioma", () => {
  const voices = [{ lang: "pt-BR", localService: false }, { lang: "en-US", localService: true }];
  const say = vi.fn();
  vi.stubGlobal("speechSynthesis", { getVoices: () => voices, cancel: vi.fn(), speak: say });
  vi.stubGlobal("SpeechSynthesisUtterance", class {});
  try {
    expect(speak("Olá", "pt")).toBe(false);
    expect(say).not.toHaveBeenCalled();
    expect(speak("Hello", "en")).toBe(true);
    expect(say).toHaveBeenCalledWith(expect.objectContaining({ voice: voices[1] }));
  } finally {
    vi.unstubAllGlobals();
  }
});
