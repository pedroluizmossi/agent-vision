import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api } from "@/api";
import { Markdown } from "@/components/Content";
import { WorkItemMarkdown, type WorkItemImageSource } from "@/components/WorkItemMarkdown";
import i18n from "@/lib/i18n";

// Como o texto de um work item aparece: títulos menores, listas, tabela e as imagens, que vêm só pelo daemon.

const source: WorkItemImageSource = { projectId: "p1", provider: "azure_devops", id: "345" };
const attachment = "https://dev.azure.com/acme/P/_apis/wit/attachments/1ab2c3d4-0000-4000-8000-00000000000f?fileName=tela.png";

beforeEach(async () => { await i18n.changeLanguage("pt-BR"); });
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function show(text: string, from: WorkItemImageSource | null = source) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}><WorkItemMarkdown text={text} source={from} /></QueryClientProvider>,
  );
}

test("títulos abaixo do título do item, listas aninhadas, código e tabela com rolagem própria", () => {
  const { container } = show("# Modelo\n\n## \\[### Parte ###\\]\n\n- pai\n  - `f1`\n- fim\n\n3. três\n\n| a | b |\n| --- | --- |\n| c\\|d | e |\n\nx \\<img src=y\\>");
  expect(screen.getByRole("heading", { level: 4, name: "Modelo" }).className).toContain("text-sm");
  expect(screen.getByRole("heading", { level: 5, name: "[### Parte ###]" })).toBeTruthy();
  const nested = within(screen.getByText("pai")).queryByText("f1") ?? screen.getByText("f1");
  expect(nested.closest("ul")?.parentElement?.tagName).toBe("LI");
  expect(screen.getByText("três").closest("ol")?.getAttribute("start")).toBe("3");
  expect(screen.getByRole("cell", { name: "c|d" }).closest("div")?.className).toContain("overflow-x-auto");
  expect(container.textContent).toContain("x <img src=y>");
  expect(container.querySelector("img")).toBeNull();
});

test("imagem de fora vem sozinha pelo daemon, nunca direto do site, e o clique nela abre maior", async () => {
  const fetched = vi.spyOn(api, "workItemImage").mockResolvedValue(new Blob(["x"], { type: "image/png" }));
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:fora");
  show("![tela de login](https://suporte.example/a/?name=i.png)");
  const image = await screen.findByRole("img", { name: "tela de login" });
  expect(image.getAttribute("src")).toBe("blob:fora");
  expect(fetched).toHaveBeenCalledWith("p1", "azure_devops", "345", "https://suporte.example/a/?name=i.png");
  fireEvent.click(screen.getByRole("button", { name: "Ampliar tela de login" }));
  expect(await screen.findByRole("dialog", { name: "tela de login" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Fechar" }));
  fireEvent.error(image);
  expect(screen.getByText("Não foi possível carregar a imagem")).toBeTruthy();
  const opened = vi.spyOn(window, "open").mockReturnValue(null);
  fireEvent.click(screen.getByRole("button", { name: "Abrir no navegador" }));
  expect(opened).toHaveBeenCalledWith("https://suporte.example/a/?name=i.png", "_blank", "noopener,noreferrer");
});

test("anexo do Azure vem pelo daemon como blob, revogado ao desmontar", async () => {
  const blob = new Blob(["x"], { type: "image/png" });
  const fetched = vi.spyOn(api, "workItemImage").mockResolvedValue(blob);
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:item");
  const revoke = vi.fn();
  vi.stubGlobal("URL", Object.assign(URL, { revokeObjectURL: revoke }));
  const { unmount } = show(`antes ![tela](${attachment}) depois`);
  const image = await screen.findByRole("img", { name: "tela" });
  expect(image.getAttribute("src")).toBe("blob:item");
  expect(fetched).toHaveBeenCalledWith("p1", "azure_devops", "345", attachment);
  unmount();
  expect(revoke).toHaveBeenCalledWith("blob:item");
});

test("falha do anexo mostra o motivo e o link", async () => {
  vi.spyOn(api, "workItemImage").mockRejectedValue(new ApiError("a imagem passa de 10 MB", 400));
  show(`![tela](${attachment})`);
  expect(await screen.findByText("a imagem passa de 10 MB")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Abrir no navegador" })).toBeTruthy();
});

test("sem o item de origem, ou com endereço que não serve, nada é buscado", () => {
  const fetched = vi.spyOn(api, "workItemImage");
  const { container } = show(
    `![tela](${attachment})\n\n![a](http://e.example/i.png)\n\n![b](data:image/png;base64,AAAA)\n\n<picture><source srcset="https://e.example/s.png"><img src="https://e.example/p.png" alt="p"></picture>`,
    null,
  );
  expect(screen.getByRole("group", { name: "tela" })).toBeTruthy();
  expect(screen.getByRole("group", { name: "p" })).toBeTruthy();
  expect(container.querySelector("img, source, picture")).toBeNull();
  expect(fetched).not.toHaveBeenCalled();
});

test("a conversa continua com as imagens de sempre", () => {
  const { container } = render(<Markdown text="![x](https://e.example/i.png)" />);
  expect(container.querySelector("img")?.getAttribute("src")).toBe("https://e.example/i.png");
});

test("o pedido da imagem leva o token no cabeçalho, nunca na URL", async () => {
  const request = vi.fn(async (_url: string, _init?: RequestInit) => new Response("x", { status: 200 }));
  vi.stubGlobal("fetch", request);
  await api.workItemImage("p1", "azure_devops", "345", attachment);
  const url = String(request.mock.calls.at(-1)![0]);
  expect(url).toContain("/projects/p1/work-items/345/image?provider=azure_devops&url=https%3A%2F%2Fdev.azure.com");
  expect(url).not.toContain("token");
  request.mockImplementation(async () => new Response(JSON.stringify({ error: "não deu" }), { status: 502 }));
  await waitFor(() => expect(api.workItemImage("p1", "azure_devops", "345", attachment)).rejects.toThrow("não deu"));
});

test("imagem sem nome é salva no idioma do app, com a extensão do que ela é", async () => {
  await i18n.changeLanguage("en");
  vi.spyOn(api, "workItemImage").mockResolvedValue(new Blob(["x"], { type: "image/webp" }));
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:x");
  const clicked = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
  show("![](https://suporte.example/a/)");
  fireEvent.contextMenu(await screen.findByRole("button", { name: /^Enlarge/ }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Save image…" }));
  await waitFor(() => expect(clicked).toHaveBeenCalled());
  expect((clicked.mock.contexts[0] as HTMLAnchorElement).download).toBe("image.webp");
});
