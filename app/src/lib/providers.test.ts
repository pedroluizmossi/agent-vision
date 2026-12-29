import { expect, test } from "vitest";
import type { Provider } from "@/api";
import { queryClient, keys } from "./daemon/cache";
import { itemHome, linkUrl, offers, parseItemLink, providerOf } from "./providers";

test("o endereço de um PR ou de uma issue sai da regra do provedor", () => {
  const link = { provider: "github", kind: "pull" as const, host: "github.com", owner: "dono", repo: "app", number: 7 };
  expect(linkUrl(link)).toBe("https://github.com/dono/app/pull/7");
  expect(linkUrl({ ...link, kind: "issue" })).toBe("https://github.com/dono/app/issues/7");
  expect(linkUrl({ ...link, provider: "gitlab" })).toBe("");
  expect(linkUrl({ ...link, host: "outro.com" })).toBe("");
});

test("os itens de uma organização moram no mesmo lugar nas duas formas do host", () => {
  const home = itemHome("azure_devops", "https://dev.azure.com/Acme/Loja/_boards/board/t/Time");
  expect(home).toBe("https://dev.azure.com/acme/");
  expect(itemHome("azure_devops", "https://acme.visualstudio.com/Loja/_workitems/edit/3")).toBe(home);
  for (const url of [
    "https://dev.azure.com/acme/_workitems/edit/9", "https://acme.visualstudio.com/DefaultCollection/Loja/_workitems/edit/9",
    "https://dev.azure.com/acme/Loja/_boards/board/t/Time/Stories?workitem=9",
  ]) expect(parseItemLink(url), url).toEqual({ provider: "azure_devops", id: "9", home });
});

test("a regra com o host escrito vale antes da que aceita qualquer host", () => {
  const github = providerOf("github")!;
  const gitea = { ...github, id: "gitea", label: "Gitea", rules: { ...github.rules, places: [{ ...github.rules.places[0]!, host: "codeberg.org" }] } } as Provider;
  queryClient.setQueryData(keys.providers, [github, gitea]);
  expect(parseItemLink("https://codeberg.org/a/b/issues/5")).toMatchObject({ provider: "gitea", id: "5" });
  expect(parseItemLink("https://git.empresa.com/a/b/issues/5")).toMatchObject({ provider: "github", id: "5" });
  queryClient.removeQueries({ queryKey: keys.providers });
});

test("a lista do daemon vale sobre a que vem com o app", () => {
  expect(offers(providerOf("github")!, "pulls") && offers(providerOf("azure_devops")!, "pulls") && !offers(providerOf("ai-memory")!, "pulls")).toBe(true);
  const gitlab = { ...providerOf("github")!, id: "gitlab", label: "GitLab", enabled: false } as Provider;
  queryClient.setQueryData(keys.providers, [gitlab]);
  expect(providerOf("github")).toBeNull();
  expect(offers(providerOf("gitlab")!, "pulls")).toBe(false);
  queryClient.removeQueries({ queryKey: keys.providers });
});
