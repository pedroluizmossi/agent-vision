import i18next from "i18next";
import { expect, test } from "vitest";
import type { WorkItemChange, WorkWatchStatus } from "@/api";
import { planDelivery } from "@/lib/notice-delivery";
import { workItemRule } from "@/lib/notify";
import { DEFAULT_SETTINGS } from "@/lib/user-settings";
import { boardCheck, changeText, isUnseen, unseenCount, unseenItems, unseenMention } from "@/lib/work-watch";

const change = (patch: Partial<WorkItemChange>): WorkItemChange => ({
  provider: "azure_devops",
  id: "1",
  title: "Checkout",
  url: "https://dev.azure.com/o/p/_workitems/edit/1",
  kind: "state",
  from: "New",
  to: "Active",
  at: "2026-12-01T10:00:00Z",
  projects: ["p1"],
  seen: false,
  ...patch,
});

const status = (changes: WorkItemChange[]): WorkWatchStatus => ({
  interval_secs: 300,
  boards: [
    { provider: "azure_devops", label: "a", projects: ["p1"], checked_at: "2026-12-01T10:05:00Z", error: null },
    { provider: "azure_devops", label: "b", projects: ["p1", "p2"], checked_at: "2026-12-01T10:00:00Z", error: "429" },
  ],
  changes,
  mentions: [],
});

test("novo é o item com mudança não vista, da fonte e do projeto, e o que saiu da lista não conta", () => {
  const watch = status([
    change({ id: "1" }),
    change({ id: "1", kind: "commented", to: "2" }),
    change({ id: "2", seen: true }),
    change({ id: "3", kind: "removed" }),
    change({ id: "4", projects: ["p2"] }),
    change({ id: "5", provider: "github" }),
  ]);
  expect([...unseenItems(watch, "azure_devops", "p1")]).toEqual(["1"]);
  expect([...unseenItems(watch, "azure_devops", null)]).toEqual(["1", "4"]);
  expect(unseenCount(watch)).toBe(3);
  expect(unseenCount(undefined)).toBe(0);
});

test("o mesmo número em dois repositórios são dois itens", () => {
  const url = (repo: string) => `https://github.com/acme/${repo}/issues/12`;
  const watch = status([
    change({ provider: "github", id: "12", url: url("api") }),
    change({ provider: "github", id: "12", url: url("site"), projects: ["p2"] }),
    change({ provider: "github", id: "12", url: url("docs"), seen: true }),
  ]);
  expect(unseenCount(watch)).toBe(2);
  expect(isUnseen(watch, { provider: "github", id: "12", url: url("api") })).toBe(true);
  expect(isUnseen(watch, { provider: "github", id: "12", url: url("docs") })).toBe(false);
});

test("a menção só é nova enquanto não foi vista", () => {
  const watch = status([change({ id: "7", kind: "mentioned" }), change({ id: "8", kind: "mentioned", seen: true })]);
  const url = change({}).url;
  expect(unseenMention(watch, { provider: "azure_devops", id: "7", url })).toBe(true);
  expect(unseenMention(watch, { provider: "azure_devops", id: "8", url })).toBe(false);
});

test("a menção vista não volta a ser nova pelo mesmo número em outra organização", () => {
  const url = (org: string) => `https://dev.azure.com/${org}/p/_workitems/edit/7`;
  const watch = status([
    change({ id: "7", kind: "mentioned", url: url("orgA"), seen: true }),
    change({ id: "7", kind: "mentioned", url: url("orgB") }),
  ]);
  expect(unseenMention(watch, { provider: "azure_devops", id: "7", url: url("orgA") })).toBe(false);
  expect(unseenMention(watch, { provider: "azure_devops", id: "7", url: url("orgB") })).toBe(true);
});

test("a leitura do projeto é a mais antiga dos boards dele, com o erro de qualquer um", () => {
  expect(boardCheck(status([]), "azure_devops", "p1")).toEqual({ checkedAt: "2026-12-01T10:00:00Z", error: "429" });
  expect(boardCheck(status([]), "azure_devops", "p3")).toBeNull();
});

test("cada mudança vira uma linha legível", async () => {
  await i18next.changeLanguage("pt-BR");
  const t = i18next.t;
  expect(changeText(change({}), t)).toBe("Estado: New → Active");
  expect(changeText(change({ kind: "assignee", from: null, to: "Ana" }), t)).toBe("Responsável: nenhum → Ana");
  expect(changeText(change({ kind: "commented", to: "2" }), t)).toBe("2 comentários novos");
  expect(changeText(change({ kind: "blocked", to: "false" }), t)).toBe("Desbloqueado");
  expect(changeText(change({ kind: "mentioned" }), t)).toBe("Você foi mencionado");
});

test("o aviso das mudanças segue o liga e desliga e o canal", () => {
  const plan = (settings: typeof DEFAULT_SETTINGS, focused: boolean) => planDelivery(workItemRule(settings), settings, focused);
  expect(plan(DEFAULT_SETTINGS, false)).toEqual({ event: "cost", system: true, toast: false, sound: false });
  expect(plan(DEFAULT_SETTINGS, true)).toEqual({ event: "cost", system: false, toast: true, sound: false });
  expect(plan({ ...DEFAULT_SETTINGS, notifyWorkItems: false }, false)).toBeNull();
  expect(plan({ ...DEFAULT_SETTINGS, notifications: false }, false)).toBeNull();
});
