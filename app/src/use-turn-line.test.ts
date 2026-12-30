import { act, renderHook } from "@testing-library/react";
import type { UIMessage } from "@tanstack/ai";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Task } from "@/api";
import { TOOL_HOLD_MS, useCallInLine, useTurnLine } from "@/hooks/use-turn-line";
import type { PartialMode } from "@/lib/turn-status";
import { taskDefaults } from "@/test/fixtures";

const task = { ...taskDefaults, id: "t1", status: "running" } as Task;
const user = { id: "u", role: "user", parts: [{ type: "text", content: "rode" }] } as UIMessage;
/** Os `done` primeiros comandos já responderam. */
const commands = (total: number, done: number) => [user, {
  id: "a", role: "assistant",
  parts: Array.from({ length: total }, (_, i) => [
    { type: "tool-call", id: `c${i + 1}`, name: "Bash", input: { command: `passo ${i + 1}` }, state: "input-complete" },
    ...(i < done ? [{ type: "tool-result", toolCallId: `c${i + 1}`, content: "ok", state: "complete" }] : []),
  ]).flat(),
} as UIMessage];

const open = (messages: UIMessage[]) => renderHook(
  (props: { task: Task; messages: UIMessage[]; partial?: PartialMode }) => {
    const line = useTurnLine(props.task, props.messages, props.partial);
    return { line, call: useCallInLine(line) };
  },
  { initialProps: { task, messages } as { task: Task; messages: UIMessage[]; partial?: PartialMode } },
);

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

test("numa sequência rápida a linha segura o comando que acabou até chegar o próximo", () => {
  const { result, rerender } = open(commands(1, 0));
  expect(result.current.line).toMatchObject({ kind: "tool", id: "c1" });
  for (let i = 1; i < 6; i++) {
    rerender({ task, messages: commands(i, i) });
    expect(result.current.line).toMatchObject({ kind: "tool", id: `c${i}`, ended: true });
    expect(result.current.call.busy).toBe(true);
    // Pensar ou escrever por um instante entre dois comandos também não troca a linha.
    act(() => void vi.advanceTimersByTime(TOOL_HOLD_MS / 3));
    rerender({ task, messages: commands(i, i), partial: "writing" });
    act(() => void vi.advanceTimersByTime(TOOL_HOLD_MS / 3));
    expect(result.current.line).toMatchObject({ kind: "tool", id: `c${i}` });
    rerender({ task, messages: commands(i + 1, i) });
    expect(result.current.line).toMatchObject({ kind: "tool", id: `c${i + 1}` });
    expect(result.current.line).not.toHaveProperty("ended");
  }
});

test("sem outro comando, a linha passa a Trabalhando… sem sair da tela, e some com o fim do turno", () => {
  const { result, rerender } = open(commands(1, 0));
  rerender({ task, messages: commands(1, 1) });
  act(() => void vi.advanceTimersByTime(TOOL_HOLD_MS));
  expect(result.current).toEqual({ line: { kind: "working" }, call: { call: null, busy: true } });
  rerender({ task: { ...task, status: "completed" }, messages: commands(1, 1) });
  expect(result.current).toEqual({ line: null, call: { call: null, busy: false } });
});

test("o que pede atenção e outra tarefa entram na hora, sem o comando de antes", () => {
  const { result, rerender } = open(commands(1, 0));
  rerender({ task: { ...task, waiting: "permission" }, messages: commands(1, 1) });
  expect(result.current.line).toEqual({ kind: "permission" });
  rerender({ task, messages: commands(1, 1) });
  expect(result.current.line).toEqual({ kind: "working" });
  rerender({ task, messages: commands(2, 1) });
  rerender({ task: { ...task, id: "t2" }, messages: commands(1, 1) });
  expect(result.current.line).toEqual({ kind: "working" });
});

test("antes da primeira coisa do agent, quem diz Trabalhando… é a conversa", () => {
  expect(open([user]).result.current).toEqual({ line: null, call: { call: null, busy: false } });
});

test("entre uma ferramenta e outra do subagente, a linha segura a última dele", () => {
  const spawn = { type: "tool-call", id: "s", name: "Agent", input: { description: "Procurar" }, state: "input-complete" };
  const nested = (done: boolean) => [user, {
    id: "a", role: "assistant", metadata: { parents: { n: "s" } },
    parts: [spawn, { type: "tool-call", id: "n", name: "Bash", input: { command: "rg x" }, state: "input-complete" },
      ...(done ? [{ type: "tool-result", toolCallId: "n", content: "ok", state: "complete" }] : [])],
  } as unknown as UIMessage];
  const { result, rerender } = open(nested(false));
  expect(result.current.line).toMatchObject({ id: "n", parent: "s" });
  rerender({ task, messages: nested(true) });
  expect(result.current.line).toMatchObject({ id: "n", ended: true });
  act(() => void vi.advanceTimersByTime(TOOL_HOLD_MS));
  expect(result.current.line).toMatchObject({ id: "s", detail: "Procurar" });
});
