import { expect, test } from "vitest";
import type { TaskEvent } from "@/api";
import { commandBlock } from "@/test/fixtures";
import { assistantReplies } from "./planned-work-assistant";

test("a resposta é achada pelo pedido, também quando ele levou o resultado de um comando", () => {
  const events = [
    { type: "user_message", text: `divida\n\n${commandBlock("ls")}` }, { type: "message", text: "Pronto." },
  ].map((event, i) => ({ ...event, task_id: "t", seq: i + 1, ts: "2026-12-28T10:00:00Z" }) as TaskEvent);
  expect(assistantReplies(events).get("divida")?.messages).toEqual(["Pronto."]);
});
