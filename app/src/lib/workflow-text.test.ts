import { beforeAll, describe, expect, test } from "vitest";
import type { WorkflowCause, WorkflowNotice } from "@/api";
import i18n from "@/lib/i18n";
import { taskName } from "@/lib/task-name";
import { causeText, noticeText } from "@/lib/workflow-text";

const CAUSES: WorkflowCause[] = [
  { kind: "task_failed", task: "t1", detail: "boom" }, { kind: "task_cancelled", task: "t1" }, { kind: "task_deleted" }, { kind: "waited", name: "API" },
  { kind: "item_failed", name: "API", detail: "boom" }, { kind: "rejected", comment: "no" }, { kind: "review", reason: { kind: "not_finished" }, found: "" },
  { kind: "dependency", step: "a" }, { kind: "condition" }, { kind: "cancelled_by_person" }, { kind: "deadline" }, { kind: "step_cancelled", step: "a" },
  { kind: "step_failed", step: "a", detail: "boom" }, { kind: "step_rejected", step: "a", comment: null }, { kind: "with_failures", names: ["API"] },
];

describe("em inglês, nada do motor sai em português", () => {
  beforeAll(async () => void (await i18n.changeLanguage("en")));

  test("todo motivo tem texto próprio", () => {
    const t = i18n.t.bind(i18n);
    const said = CAUSES.map((cause) => causeText(t, cause));
    for (const text of said) expect(text, text).not.toMatch(/workflows\.|[ãçõéáí]/);
    expect(new Set(said).size).toBe(CAUSES.length);
    expect(causeText(t, { kind: "with_failures", names: ["fazer", "Tela"] }, (id) => (id === "fazer" ? "Run the parts" : id)))
      .toBe("Finished without: Run the parts, Tela. Resume to try only what failed.");
  });

  test("a notificação usa o motivo e, sem ele, o texto do daemon", () => {
    const notice: WorkflowNotice = { workflow: "W", status: "waiting_human", detail: "Partes: API. A revisão aprovou." };
    const t = i18n.t.bind(i18n);
    expect(noticeText(t, notice)).toBe(notice.detail);
    expect(noticeText(t, { ...notice, about: "Parts: API", ask: { kind: "approved" } })).toBe("Parts: API: The review approved it. Now it is your turn.");
  });

  test("a revisão de um passo tem o nome no idioma da tela; a tarefa comum fica como a pessoa a chamou", () => {
    const title = "Strict: revisão de API";
    expect(taskName({ prompt: "x", title, meta: { "workflow-run.review": "t1" } })).toBe("Strict: review of API");
    expect(taskName({ prompt: "x", title, meta: {} })).toBe(title);
  });
});
