import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { CenterEditorSplit } from "@/components/CenterEditorSplit";
import i18n from "@/lib/i18n";
import { resetFileDrafts } from "@/lib/file-drafts";
import { openCenterFile, TaskWorkspaceProvider, useWorkspaceStore } from "@/lib/task-workspace";

const PATH = "notas.txt";

function Open() {
  const store = useWorkspaceStore();
  return (
    <>
      <button onClick={() => openCenterFile(store, "p1", PATH, "view")}>abrir no um</button>
      <button onClick={() => openCenterFile(store, "p2", PATH, "view")}>abrir no dois</button>
    </>
  );
}

beforeEach(async () => {
  localStorage.clear();
  resetFileDrafts();
  await i18n.changeLanguage("pt-BR");
  vi.restoreAllMocks();
  vi.spyOn(api, "projects").mockResolvedValue([
    { id: "p1", name: "um", path: "/dev/um", created_at: "2026-01-01T00:00:00Z" },
    { id: "p2", name: "dois", path: "/dev/dois", created_at: "2026-01-01T00:00:00Z" },
  ] as never);
  vi.spyOn(api, "projectChanges").mockResolvedValue(null);
  vi.spyOn(api, "projectFile").mockImplementation(async (id) => ({ text: `# ${id}\n`, revision: `r-${id}` }));
  vi.spyOn(api, "saveProjectFile").mockResolvedValue({ revision: "r2" });
});

test("o aviso de arquivo salvo não passa para o arquivo de mesmo nome de outro projeto", async () => {
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <TaskWorkspaceProvider><CenterEditorSplit><Open /></CenterEditorSplit></TaskWorkspaceProvider>
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: "abrir no um" }));
  fireEvent.click(await screen.findByRole("button", { name: "Editar" }));
  fireEvent.change(await screen.findByRole("textbox", { name: `Editar ${PATH}` }), { target: { value: "# editado\n" } });
  fireEvent.click(screen.getByRole("button", { name: "Salvar" }));
  expect(await screen.findByText("Arquivo salvo")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "abrir no dois" }));
  expect(await screen.findByDisplayValue(/# p2/)).toBeTruthy();
  expect(screen.queryByText("Arquivo salvo")).toBeNull();
});
