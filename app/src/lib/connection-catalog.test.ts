import { expect, test } from "vitest";
import type { PluginInfo } from "@/api";
import { connectionCatalog } from "@/lib/connection-catalog";

const plugin = (id: string, enabled: boolean) => ({
  id, enabled, status: enabled ? "enabled" : "disabled",
  manifest: { contributes: { connections: [{ label: id, name: id, transport: { kind: "http", url: `https://${id}.com/mcp` } }] } },
}) as unknown as PluginInfo;

test("o catálogo junta as sugestões dos plugins ligados às que não têm plugin", () => {
  const labels = (plugins?: PluginInfo[]) => connectionCatalog(plugins).map((e) => e.label);
  expect(labels()).toEqual(["Context7", "Playwright", "Sentry"]);
  expect(labels([plugin("GitHub", true), plugin("Jira", false)])).toEqual(["Context7", "GitHub", "Playwright", "Sentry"]);
  expect(connectionCatalog([plugin("GitHub", true)]).find((e) => e.label === "GitHub")).toMatchObject({
    id: "GitHub:GitHub", input: { name: "GitHub", enabled: true, transport: { url: "https://GitHub.com/mcp" } },
  });
});
