import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderHook, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { api } from "@/api";
import { useSkill, useSkillCandidates } from "@/lib/connections";

test("a skill chamada import não divide o cache com a lista de importação", async () => {
  const detail = { name: "import", content: "# import" } as unknown as Awaited<ReturnType<typeof api.skill>>;
  vi.spyOn(api, "skillCandidates").mockResolvedValue([]);
  vi.spyOn(api, "skill").mockResolvedValue(detail);
  const client = new QueryClient();
  const { result } = renderHook(() => ({ list: useSkillCandidates(true).data, skill: useSkill("import").data }), {
    wrapper: ({ children }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>,
  });
  await waitFor(() => expect(result.current).toEqual({ list: [], skill: detail }));
});
