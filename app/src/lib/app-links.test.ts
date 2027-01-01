import { expect, test } from "vitest";
import { appLink } from "@/lib/app-links";

test("só telas conhecidas e páginas da documentação viram link", () => {
  expect(appLink("av:open/schedules")).toEqual({ kind: "screen", to: "/schedules" });
  expect(appLink("av:open/")).toEqual({ kind: "screen", to: "/" });
  expect(appLink("av:docs/guias/app/bots.md#vinculos")).toEqual({ kind: "doc", target: "guias/app/bots.md#vinculos" });
  expect(appLink("av:open/tasks/11111111-2222-3333-4444-555555555555")).toEqual({ kind: "task", id: "11111111-2222-3333-4444-555555555555" });
  for (const url of ["av:open/nada", "av:docs/../segredo.md", "av:docs/a.txt", "av:delete/tudo", "https://exemplo.com", "av:open/tasks/x?y=1"]) {
    expect(appLink(url), url).toBeNull();
  }
});
