import { afterEach, describe, expect, test, vi } from "vitest";
import { QueryClient } from "@tanstack/react-query";
import { toast } from "@ui-sdk/react/toast";
import type { Task } from "@/api";
import { beep, planDelivery, planTestNotification } from "@/lib/notice-delivery";
import { endingRule, jobRule, notifyTest, taskEvent, waitingRule } from "@/lib/notify";
import { DEFAULT_SETTINGS, loadUserSettings, type UserSettings } from "@/lib/user-settings";

type Finished = Pick<Task, "status" | "parent_id">;

const qc = new QueryClient();
const completed: Finished = { status: "completed", parent_id: null };
const away = { focused: false, viewing: false };
const elsewhere = { focused: true, viewing: false };
type View = { focused: boolean; viewing: boolean };
const planNotification = (task: Finished, s: UserSettings, view: View) => planDelivery(endingRule(task, s, view.viewing), s, view.focused);
const planApprovalNotification = (s: UserSettings, view: View) => planDelivery(waitingRule(s, view.viewing), s, view.focused);
const planJobNotification = (job: Parameters<typeof jobRule>[0], s: UserSettings, focused: boolean) => planDelivery(jobRule(job, s), s, focused);
const settings = (patch: Partial<UserSettings> = {}): UserSettings => ({ ...DEFAULT_SETTINGS, ...patch });

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("taskEvent", () => {
  test("para revisar tem evento próprio; só estado final gera evento", () => {
    expect(taskEvent(completed)).toBe("completed");
    expect(taskEvent({ status: "review" })).toBe("review");
    expect(taskEvent({ status: "waiting" })).toBeNull();
    expect(taskEvent({ status: "blocked" })).toBeNull();
    expect(taskEvent({ status: "failed" })).toBe("failed");
    expect(taskEvent({ status: "cancelled" })).toBe("cancelled");
    expect(taskEvent({ status: "running" })).toBeNull();
  });
});

describe("planNotification", () => {
  test("o liga/desliga geral vence as outras escolhas", () => {
    expect(planNotification(completed, settings({ notifications: false }), away)).toBeNull();
  });

  test("cada evento segue a própria escolha; cancelada fica de fora por padrão", () => {
    expect(planNotification(completed, settings(), away)?.event).toBe("completed");
    expect(planNotification({ ...completed, status: "failed" }, settings(), away)?.event).toBe("failed");
    expect(planNotification({ ...completed, status: "cancelled" }, settings(), away)).toBeNull();
    expect(planNotification({ ...completed, status: "cancelled" }, settings({ notifyCancelled: true }), away)?.event)
      .toBe("cancelled");
    expect(planNotification(completed, settings({ notifyCompleted: false }), away)).toBeNull();
    expect(planNotification({ ...completed, status: "failed" }, settings({ notifyFailed: false }), away)).toBeNull();
  });

  test("worktree aguardando revisão tem escolha própria, independente de concluída", () => {
    const review: Finished = { ...completed, status: "review" };
    expect(planNotification(review, settings({ notifyCompleted: false }), away)?.event).toBe("review");
    expect(planNotification(review, settings({ notifyReview: false }), away)).toBeNull();
  });

  test("subtarefas delegadas só avisam quando pedido", () => {
    const child = { ...completed, parent_id: "pai" };
    expect(planNotification(child, settings(), away)).toBeNull();
    expect(planNotification(child, settings({ notifySubtasks: true }), away)?.event).toBe("completed");
  });

  test("não avisa de quem já está na tela da tarefa com a janela em foco", () => {
    for (const notifyChannel of ["both", "app", "system"] as const) {
      expect(planNotification(completed, settings({ notifyChannel }), { focused: true, viewing: true })).toBeNull();
    }
  });

  test("sistema + app: sistema fora de foco, toast em outra tela", () => {
    expect(planNotification(completed, settings(), away)).toEqual({ event: "completed", system: true, toast: false, sound: false });
    expect(planNotification(completed, settings(), elsewhere)).toEqual({ event: "completed", system: false, toast: true, sound: false });
  });

  test("só no app e só do sistema ignoram o foco", () => {
    const app = settings({ notifyChannel: "app" });
    const system = settings({ notifyChannel: "system" });
    expect(planNotification(completed, app, away)).toMatchObject({ system: false, toast: true });
    expect(planNotification(completed, app, elsewhere)).toMatchObject({ system: false, toast: true });
    expect(planNotification(completed, system, away)).toMatchObject({ system: true, toast: false });
    expect(planNotification(completed, system, elsewhere)).toMatchObject({ system: true, toast: false });
  });

  test("o som acompanha o aviso quando ligado", () => {
    expect(planNotification(completed, settings({ notifySound: true }), away)?.sound).toBe(true);
  });
});

describe("aviso de teste", () => {
  test("segue canal e som, sem filtros de evento", () => {
    const s = settings({ notifyCompleted: false, notifySound: true });
    expect(planTestNotification(s)).toEqual({ event: "completed", system: true, toast: true, sound: true });
    expect(planTestNotification(settings({ notifyChannel: "app" }))).toMatchObject({ system: false, toast: true });
    expect(planTestNotification(settings({ notifyChannel: "system" }))).toMatchObject({ system: true, toast: false });
  });

  test("mostra o toast e toca o bipe com Web Audio", () => {
    const success = vi.spyOn(toast, "success").mockReturnValue("t");
    const started = vi.fn();
    const param = { value: 0, setValueAtTime: vi.fn(), exponentialRampToValueAtTime: vi.fn() };
    const node = { connect: (target: unknown) => target };
    vi.stubGlobal("AudioContext", class {
      currentTime = 0;
      destination = {};
      createOscillator() {
        return { ...node, type: "", frequency: { value: 0 }, start: started, stop: vi.fn(), onended: null };
      }
      createGain() {
        return { ...node, gain: param };
      }
      close() {
        return Promise.resolve();
      }
    });
    notifyTest(settings({ notifyChannel: "app", notifySound: true }));
    expect(success).toHaveBeenCalledOnce();
    expect(started).toHaveBeenCalledOnce();
  });

  test("o bipe não quebra sem AudioContext", () => {
    vi.stubGlobal("AudioContext", undefined);
    expect(() => beep()).not.toThrow();
  });
});

describe("planApprovalNotification", () => {
  test("avisa do pedido de permissão pelo canal escolhido, menos para quem já olha a tarefa", () => {
    expect(planApprovalNotification(settings(), away)).toEqual({ event: "approval", system: true, toast: false, sound: false });
    expect(planApprovalNotification(settings(), elsewhere)).toMatchObject({ system: false, toast: true });
    expect(planApprovalNotification(settings(), { focused: true, viewing: true })).toBeNull();
    expect(planApprovalNotification(settings({ notifyApproval: false }), away)).toBeNull();
    expect(planApprovalNotification(settings({ notifications: false }), away)).toBeNull();
  });
});

describe("migração das configurações", () => {
  test("o booleano antigo continua valendo e o resto ganha padrões", () => {
    localStorage.setItem("av.settings", JSON.stringify({ notifications: false }));
    const loaded = loadUserSettings();
    expect(loaded.notifications).toBe(false);
    expect(loaded).toMatchObject({
      notifyCompleted: true,
      notifyFailed: true,
      notifyCancelled: false,
      notifyReview: true,
      notifySubtasks: false,
      notifyChannel: "both",
      notifySound: false,
    });
  });

  test("valores inválidos voltam ao padrão", () => {
    localStorage.setItem("av.settings", JSON.stringify({ notifyChannel: "pombo", notifySound: "sim", notifyFailed: 0 }));
    expect(loadUserSettings()).toMatchObject({ notifyChannel: "both", notifySound: false, notifyFailed: true });
  });
});

test("alerta de custo só dispara na passagem do limite e respeita o canal", async () => {
  const { crossedCost, notifyCostAlert } = await import("@/lib/notify");
  expect(crossedCost(0.5, 1.2, 1)).toBe(true);
  expect(crossedCost(1.2, 1.5, 1)).toBe(false);
  expect(crossedCost(null, 0.9, 1)).toBe(false);
  expect(crossedCost(0.5, 2, null)).toBe(false);

  const { toast } = await import("@ui-sdk/react/toast");
  const info = vi.spyOn(toast, "info");
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  localStorage.setItem("av.settings", JSON.stringify({ costAlertUsd: 1, notifyChannel: "app" }));
  const task = { id: "t", agent: "codex", prompt: "migrar o banco", role: null, cost_usd: 1.25 } as never;
  notifyCostAlert(qc, task, { cost_usd: 0.8 });
  expect(info).toHaveBeenCalledTimes(1);
  expect(info.mock.calls[0]![0]).toMatch(/^migrar o banco .*1[.,]25/);
  notifyCostAlert(qc, task, { cost_usd: 1.1 });
  expect(info).toHaveBeenCalledTimes(1);
  // Assinatura: sem gasto, o equivalente em API passa do limite e avisa; com "só gasto real", não.
  const plan = { id: "p", agent: "claude_code", prompt: "plano", role: null, cost_usd: null, api_equivalent_usd: 1.5 } as never;
  notifyCostAlert(qc, plan, { cost_usd: null, api_equivalent_usd: 0.5 });
  expect(info).toHaveBeenCalledTimes(2);
  localStorage.setItem("av.settings", JSON.stringify({ costAlertUsd: 1, notifyChannel: "app", costDisplay: "spent" }));
  notifyCostAlert(qc, plan, { cost_usd: null, api_equivalent_usd: 0.5 });
  expect(info).toHaveBeenCalledTimes(2);
  localStorage.setItem("av.settings", JSON.stringify({ costAlertUsd: 1, notifications: false }));
  notifyCostAlert(qc, task, { cost_usd: 0.2 });
  expect(info).toHaveBeenCalledTimes(2);
  localStorage.clear();
});

test("o aviso usa o nome dado à tarefa, e o item de fonte com id próprio não leva #", async () => {
  const { notifyCostAlert, notifyWorkItemChanges } = await import("@/lib/notify");
  const info = vi.spyOn(toast, "info").mockClear();
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  localStorage.setItem("av.settings", JSON.stringify({ costAlertUsd: 1, notifyChannel: "app", notifyWorkItems: true }));
  notifyCostAlert(qc, { id: "t", agent: "codex", title: "Trocar o banco", prompt: "migrar", role: "Dev", cost_usd: 2 } as never, { cost_usd: 0 });
  expect(info.mock.calls[0]![0]).toMatch(/^Trocar o banco /);
  const change = (provider: string, id: string) => ({ provider, id, title: "Erro no login" }) as never;
  notifyWorkItemChanges([change("jira", "PROJ-12"), change("github", "7")], () => "mudou");
  expect(info.mock.calls.slice(1).map(([title]) => title)).toEqual(["PROJ-12 Erro no login", "#7 Erro no login"]);
  localStorage.clear();
});

test("aviso de job: só concluído ou com falha, com o liga/desliga próprio e o canal de sempre", () => {
  const settings = { ...DEFAULT_SETTINGS, notifyChannel: "both" as const };
  expect(planJobNotification({ status: "done" }, settings, true)).toEqual({ event: "completed", system: false, toast: true, sound: false });
  expect(planJobNotification({ status: "failed" }, settings, false)).toEqual({ event: "failed", system: true, toast: false, sound: false });
  expect(planJobNotification({ status: "cancelled" }, settings, true)).toBeNull();
  expect(planJobNotification({ status: "running" }, settings, true)).toBeNull();
  expect(planJobNotification({ status: "done" }, { ...settings, notifyJobs: false }, true)).toBeNull();
  expect(planJobNotification({ status: "done" }, { ...settings, notifications: false }, true)).toBeNull();
});
