import { expect, test } from "vitest";
import { commentFormat, itemHome, parseItemLink, sourceOfLink } from "./work-item-sources";

test("um link só vale na fonte em que o item mora", () => {
  const board = { provider: "azure_devops", url: "https://dev.azure.com/Acme/Loja/_boards/board/t/Time" };
  const repo = { provider: "github", url: "https://github.com/dono/app" };
  const of = (url: string) => { const link = parseItemLink(url); return link && sourceOfLink(link, [board, repo]); };
  expect(of("https://dev.azure.com/acme/Outro/_workitems/edit/9")).toBe(board);
  expect(of("https://dev.azure.com/outra/Loja/_workitems/edit/9")).toBeNull();
  expect(of("https://github.com/Dono/App/issues/3")).toBe(repo);
  expect(of("https://github.com/dono/outro/issues/3")).toBeNull();
  for (const url of ["345", "javascript:alert(1)", "https://dev.azure.com/acme/_boards?workitem=1x", "https://github.com/d/r/pull/3"]) {
    expect(parseItemLink(url), url).toBeNull();
  }
  expect(itemHome("jira", "https://jira.example/x")).toBeNull();
  expect([commentFormat("github"), commentFormat("azure_devops"), commentFormat("jira")]).toEqual(["markdown", "plain", "plain"]);
});
