import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { expect, test, vi } from "vitest";
import type { Task } from "@/api";
import { TaskFileLinks } from "@/components/FileLinks";
import { SelectionActions } from "@/components/SelectionActions";
import { Markdown } from "@/components/Content";
import { Transcript } from "@/components/Transcript";
import i18n from "@/lib/i18n";
import { createTranscript } from "@/lib/transcript";
import { TaskWorkspaceProvider, useWorkspaceStore, type WorkspaceStore } from "@/lib/task-workspace";
import { taskDefaults } from "@/test/fixtures";

const navigate = vi.fn();
vi.mock("@tanstack/react-router", async (load) => ({ ...(await load<object>()), useNavigate: () => navigate }));

const task = { ...taskDefaults, id: "t1", cwd: "C:\\Games\\p" } as Task;
let store: WorkspaceStore;
function Store() {
  store = useWorkspaceStore();
  return null;
}

async function show(text: string, of: Task = task) {
  await i18n.changeLanguage("pt-BR");
  const messages = createTranscript().update([{ seq: 1, ts: "2026-12-22T00:00:00Z", type: "message", text }]);
  return render(
    <QueryClientProvider client={new QueryClient()}><TaskWorkspaceProvider>
      <Store />
      <TaskFileLinks task={of}><SelectionActions /><Transcript messages={messages} running={false} taskId={of.id} roots={[of.cwd]} /></TaskFileLinks>
    </TaskWorkspaceProvider></QueryClientProvider>,
  );
}

test("o arquivo citado por file:// abre no editor da tarefa, na linha, sem o [blocked]", async () => {
  const { container } = await show("Paleta (**[raster/mod.rs](file:///C:/Games/p/raster/mod.rs#L42)**): e [site](https://a.com).");
  const link = await screen.findByRole("button", { name: "raster/mod.rs" });
  expect(container.textContent).not.toContain("[blocked]");
  expect(link.title).toBe("C:/Games/p/raster/mod.rs:42");
  fireEvent.click(link);
  expect(store.get("t1")).toMatchObject({ active: "raster/mod.rs", files: [{ path: "raster/mod.rs", mode: "view", goto: { line: 42 } }] });
  expect(navigate).toHaveBeenCalledWith(expect.objectContaining({ to: "/tasks/$taskId", params: { taskId: "t1" } }));
});

test("o caminho selecionado abre pelo botão direito, e o de fora da pasta não", async () => {
  await show("raster/mod.rs:7\n\n/fora/a.rs");
  const menu = async (text: string) => {
    const node = await screen.findByText(text);
    window.getSelection()!.selectAllChildren(node);
    fireEvent.contextMenu(node);
    return screen.findAllByRole("menuitem");
  };
  const file = (items: HTMLElement[]) => items.find((item) => item.textContent === "Abrir arquivo");
  expect(file(await menu("/fora/a.rs"))).toBeUndefined();
  fireEvent.click(file(await menu("raster/mod.rs:7"))!);
  expect(store.get("t1")).toMatchObject({ active: "raster/mod.rs", files: [{ path: "raster/mod.rs", goto: { line: 7 } }] });
});

test("caminho relativo com linha também abre", async () => {
  await show("Veja [mod.rs:12](raster/mod.rs:12).");
  fireEvent.click(await screen.findByRole("button", { name: "mod.rs:12" }));
  expect(store.get("t1")?.active).toBe("raster/mod.rs");
});

test("fora da pasta da tarefa é só o nome, com o caminho na dica", async () => {
  const { container } = await show("Está em [notas.md](file:///C:/Users/ana/notas.md).");
  const name = await screen.findByText("notas.md");
  expect([name.tagName, name.title]).toEqual(["SPAN", "C:/Users/ana/notas.md"]);
  expect(container.textContent).not.toContain("[blocked]");
});

test("fora da conversa, o link para arquivo vira texto e o caminho do site não muda", async () => {
  await i18n.changeLanguage("pt-BR");
  const { container } = render(<Markdown text={"[a.rs](file:///C:/p/a.rs) e [regras](/wiki/regras)"} />);
  expect((await screen.findByText("a.rs")).title).toBe("C:/p/a.rs");
  expect(container.textContent).not.toContain("[blocked]");
  expect(screen.getByText("regras").getAttribute("data-streamdown")).toBe("link");
});

test("um link perigoso continua barrado", async () => {
  const { container } = await show("[clique](javascript:alert(1))");
  await screen.findByText(/clique/);
  expect(container.innerHTML).not.toContain("javascript:alert(1)\"");
  expect(container.querySelector("a[href], button[data-href]")).toBeNull();
});
