import { afterEach, expect, test } from "vitest";
import { setItemTitles, taskHeading, taskName } from "./task-name";

const task = { prompt: "linha um\nlinha dois", title: undefined, parent_id: null,
  source: { provider: "azure_devops", id: "196715", title: "Falha 401", url: "https://dev.azure.com/o/p/_workitems/edit/196715" } };
afterEach(() => setItemTitles(true));

test("o nome vem do usuário, do item vinculado ou do pedido", () => {
  expect(taskName(task)).toBe("#196715 · Falha 401");
  expect(taskName({ ...task, title: "Meu nome" })).toBe("Meu nome");
  // Subtarefas herdam a origem: com o nome do item, ficariam todas iguais.
  expect(taskName({ ...task, parent_id: "pai" })).toBe("linha um");
  setItemTitles(false);
  expect(taskName(task)).toBe("linha um");
  expect(taskHeading(task)).toBe(task.prompt);
});

test("a marca da imagem que abre o pedido fica fora do nome, e só ela continua", () => {
  const named = (prompt: string) => taskName({ prompt, title: undefined });
  expect(named("[Imagem 1] essa parte vem dos plugins?\ncomo?")).toBe("essa parte vem dos plugins?");
  expect(named("[Imagem 1] [Image 2]\nveja")).toBe("veja");
  expect(named("[Imagem 1]")).toBe("[Imagem 1]");
  expect(named("compare a [Imagem 1]")).toBe("compare a [Imagem 1]");
  // Sem texto, vale o nome do que foi junto.
  expect(taskName({ prompt: "", title: undefined, parts: [{ type: "reference", kind: "item", label: "#7 Login", text: "x" }] })).toBe("#7 Login");
});
