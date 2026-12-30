import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen, waitFor } from "@testing-library/react";
import { expect, test } from "vitest";
import type { TaskEvent } from "@/api";
import { LiveTranscript } from "@/components/Transcript";
import { keys } from "@/lib/daemon";
import i18n from "@/lib/i18n";
import { createTranscript } from "@/lib/transcript";

const ts = "2026-12-01T00:00:00Z";
const event = (seq: number, fields: object) => ({ task_id: "t1", seq, ts, ...fields }) as TaskEvent;
/** Quantas vezes o texto está na conversa: ao vivo, ele vem em uma palavra por elemento. */
const times = (text: string) => screen.getByRole("list").textContent!.split(text).length - 1;
const asked = [event(1, { type: "user_message", text: "conte" }), event(2, { type: "message", text: "Começo." })];

test("quando o trecho termina, o texto ao vivo fica até o gravado entrar: a conversa não encolhe no meio", async () => {
  await i18n.changeLanguage("pt-BR");
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const show = (events: TaskEvent[]) => (
    <QueryClientProvider client={client}>
      <LiveTranscript taskId="t1" running streaming seq={events.at(-1)!.seq} messages={createTranscript().update(events)} animateNew={false} />
    </QueryClientProvider>
  );
  client.setQueryData(keys.events("t1"), asked);
  const { rerender } = render(show(asked));
  act(() => void client.setQueryData(keys.partial("t1"), { task_id: "t1", seq: 2, thinking: false, text: "O trecho inteiro" }));
  await waitFor(() => expect(times("O trecho inteiro")).toBe(1));

  // O evento gravado já está no cache e tirou o texto ao vivo, mas quem monta as mensagens ainda não redesenhou.
  const done = [...asked, event(3, { type: "message", text: "O trecho inteiro" })];
  await act(async () => {
    client.setQueryData(keys.events("t1"), done);
    client.setQueryData(keys.partial("t1"), null);
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  expect(times("O trecho inteiro")).toBe(1);

  // As mensagens alcançaram o cache: fica só o gravado, uma vez.
  rerender(show(done));
  expect(times("O trecho inteiro")).toBe(1);

  // Texto ao vivo descartado sem evento novo (o turno parou): some na hora.
  act(() => void client.setQueryData(keys.partial("t1"), { task_id: "t1", seq: 3, thinking: false, text: "Pela metade" }));
  await waitFor(() => expect(times("Pela metade")).toBe(1));
  await act(async () => {
    client.setQueryData(keys.partial("t1"), null);
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  expect(times("Pela metade")).toBe(0);
});
