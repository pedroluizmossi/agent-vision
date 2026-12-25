import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { Transcript } from "@/components/Transcript";
import { openingStart, TRANSCRIPT_PAGE, TRANSCRIPT_TAIL } from "@/hooks/use-transcript-window";
import { jumpToSubagent } from "@/lib/transcript-reveal";
import i18n from "@/lib/i18n";
import { createTranscript } from "@/lib/transcript";

const ts = "2026-12-01T00:00:00Z";
const conversation = (count: number) => createTranscript().update(Array.from({ length: count }, (_, i) => (
  { seq: i + 1, ts, type: i % 2 ? "message" : "user_message", text: `texto ${i + 1}.` }
)) as never);
const shown = () => [...document.querySelectorAll("li[data-message]")].map((li) => /texto (\d+)\./.exec(li.textContent ?? "")?.[1]);

let reachTop: () => void;
beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  vi.stubGlobal("IntersectionObserver", class {
    constructor(callback: (entries: { isIntersecting: boolean }[]) => void) {
      reachTop = () => callback([{ isIntersecting: true }]);
    }
    observe() {}
    unobserve() {}
    disconnect() {}
  });
});
afterEach(() => vi.unstubAllGlobals());

test("abre só com o fim da conversa e traz as antigas ao rolar para cima", () => {
  render(<Transcript windowed messages={conversation(30)} running={false} />);
  expect(shown()).toHaveLength(TRANSCRIPT_TAIL);
  expect(shown().at(-1)).toBe("30");
  act(() => reachTop());
  expect(shown()).toHaveLength(TRANSCRIPT_TAIL + TRANSCRIPT_PAGE);
  act(() => reachTop());
  act(() => reachTop());
  expect(shown()).toHaveLength(30);
  expect(shown()[0]).toBe("1");
  expect(screen.queryByRole("button", { name: /anterior/ })).toBeNull();
});

test("o botão monta a conversa inteira de uma vez", () => {
  render(<Transcript windowed messages={conversation(30)} running={false} />);
  fireEvent.click(screen.getByRole("button", { name: "Mostrar 24 mensagens anteriores" }));
  expect(shown()).toHaveLength(30);
});

test("mensagem nova no fim não tira nenhuma de cima", () => {
  const { rerender } = render(<Transcript windowed messages={conversation(30)} running={false} />);
  const first = shown()[0];
  rerender(<Transcript windowed messages={conversation(34)} running={false} />);
  expect(shown()[0]).toBe(first);
  expect(shown().at(-1)).toBe("34");
});

test("a conversa que carrega depois de a tela montar também abre pelo fim", () => {
  const { rerender } = render(<Transcript windowed messages={[]} running={false} />);
  rerender(<Transcript windowed messages={conversation(30)} running={false} />);
  expect(shown()).toHaveLength(TRANSCRIPT_TAIL);
});

test("voltar a um ponto anterior, sem a primeira mensagem montada, reabre pelo fim", () => {
  const { rerender } = render(<Transcript windowed messages={conversation(30)} running={false} />);
  rerender(<Transcript windowed messages={conversation(10)} running={false} />);
  expect(shown()).toHaveLength(TRANSCRIPT_TAIL);
  expect(shown().at(-1)).toBe("10");
});

test("reabre alcançando a mensagem em que a leitura parou, e sem `windowed` monta tudo", () => {
  const messages = conversation(30);
  expect(openingStart(messages, messages[4]!.id)).toBe(4);
  expect(openingStart(messages, "sumiu")).toBe(30 - TRANSCRIPT_TAIL);
  expect(openingStart(conversation(3))).toBe(0);
  const { unmount } = render(<Transcript windowed openAt={messages[4]!.id} messages={messages} running={false} />);
  expect(shown()[0]).toBe("5");
  unmount();
  render(<Transcript messages={messages} running={false} />);
  expect(shown()).toHaveLength(30);
});

test("ir até um subagente antigo monta a mensagem dele antes de rolar", () => {
  const events = Array.from({ length: 30 }, (_, i) => (
    { seq: i + 1, ts, type: i % 2 ? "message" : "user_message", text: `texto ${i + 1}.` }
  )) as unknown[];
  events[3] = { seq: 4, ts, type: "tool_call", id: "sub-1", name: "Agent", input: { description: "Ler specs" } };
  const messages = createTranscript().update(events as never);
  render(<Transcript windowed messages={messages} running={false} />);
  expect(document.querySelector('[data-subagent="sub-1"]')).toBeNull();
  const scrolled: Element[] = [];
  const scroll = vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) { scrolled.push(this); });
  act(() => jumpToSubagent("sub-1", "a-4"));
  expect(scrolled).toEqual([document.querySelector('[data-subagent="sub-1"]')]);
  scroll.mockRestore();
});
