import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { TaskTools } from "@/components/TaskTools";
import i18n from "@/lib/i18n";
import { UserSettingsContext } from "@/lib/settings-context";
import { DEFAULT_SETTINGS } from "@/lib/user-settings";
import { taskDefaults } from "@/test/fixtures";

afterEach(() => vi.restoreAllMocks());

test("mostra quanto cada fonte pesa ao abrir a conversa e o que fica sob demanda", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "taskTools").mockResolvedValue({
    tools: [{ name: "jira__criar", source: "mcp:jira", bytes: 9000, loaded: false }, { name: "delegate", source: "orchestration", bytes: 1500, loaded: true }],
    sources: [
      { source: "mcp:jira", tools: 1, bytes: 9000, loaded_bytes: 0, instructions_bytes: 400 },
      { source: "orchestration", tools: 1, bytes: 1500, loaded_bytes: 1500, instructions_bytes: 500 },
    ],
    skipped: [],
  });
  const task = { ...taskDefaults, id: "t", connections: ["jira"] } as unknown as Task;
  const base = DEFAULT_SETTINGS.detailLayout;
  const settings = { ...DEFAULT_SETTINGS, detailLayout: { ...base, expanded: { ...base.expanded, tools: true } } };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <UserSettingsContext.Provider value={settings}><TaskTools task={task} /></UserSettingsContext.Provider>
    </QueryClientProvider>,
  );
  const rows = within(await screen.findByRole("list", { name: "Peso no contexto" })).getAllByRole("listitem").map((li) => li.textContent);
  expect(rows).toEqual([expect.stringMatching(/^mcp:jira400\s(byte|B)\S* · 9\skB sob demanda$/), expect.stringMatching(/^orchestration2\skB$/)]);
});
