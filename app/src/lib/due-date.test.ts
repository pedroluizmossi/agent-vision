import { beforeAll, expect, test, vi } from "vitest";

// Antes de qualquer data: o fuso vale para o arquivo inteiro.
vi.hoisted(() => { process.env.TZ = "America/Sao_Paulo"; });

import type { WorkItemChange } from "@/api";
import i18n from "@/lib/i18n";
import { dueInstant, localDay } from "@/lib/format";
import { dueState } from "@/lib/work-item-list";
import { changeText } from "@/lib/work-watch";

beforeAll(() => i18n.changeLanguage("pt-BR"));

const DUE = "2026-12-31T00:00:00Z";

test("o prazo sem hora é o dia escrito, não a véspera no fuso do Brasil", () => {
  expect(new Date(DUE).getDate()).toBe(30);
  expect(localDay(dueInstant(DUE))).toBe("31/12/2026");
  expect(localDay(dueInstant("2026-12-31"))).toBe("31/12/2026");
  expect(dueState(DUE, new Date(2026, 11, 31, 12).getTime())).toBe("soon");
  expect(dueState(DUE, new Date(2027, 0, 1, 0, 1).getTime())).toBe("late");
  const change = { kind: "due", from: null, to: DUE } as unknown as WorkItemChange;
  expect(changeText(change, i18n.t)).toContain("31/12");
});

test("o prazo com hora continua no fuso local", () => {
  expect(localDay(dueInstant("2026-12-31T03:00:00Z"))).toBe("31/12/2026");
  expect(localDay(dueInstant("2026-12-31T01:00:00Z"))).toBe("30/12/2026");
});
