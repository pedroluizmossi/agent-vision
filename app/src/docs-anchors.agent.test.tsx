import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Dialog, DialogContent } from "@ui-sdk/react/dialog";
import { afterEach, expect, test, vi } from "vitest";
import { createAgent } from "@ui-sdk/react/agent";
import i18n from "@/lib/i18n";
import DocsLibrary from "@/docs/DocsLibrary";

const scrolled: Element[] = [];
const original = Element.prototype.scrollIntoView;
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  scrolled.length = 0;
  Element.prototype.scrollIntoView = original;
});

async function open(topic: string) {
  Element.prototype.scrollIntoView = vi.fn(function (this: Element) { scrolled.push(this); });
  const view = render(
    <QueryClientProvider client={new QueryClient()}>
      <Dialog open>
        <DialogContent>
          <DocsLibrary initial={topic} expanded={false} onExpand={vi.fn()} />
        </DialogContent>
      </Dialog>
    </QueryClientProvider>,
  );
  await waitFor(() => expect(document.querySelector("article h2")).toBeTruthy(), { timeout: 5_000 });
  return view;
}

/** O que foi levado à tela dentro do texto (a lista de páginas também rola sozinha). */
const inArticle = () => scrolled.filter((el) => el.closest("article"));

test("o link para uma seção com pontuação no título leva até ela, como no GitHub", async () => {
  await open("referencia/plugins.md#triggersfire");
  await waitFor(() => expect(inArticle().map((el) => el.textContent)).toContain("triggers/fire"));
});

test("o título com várias barras e espaços também é encontrado", async () => {
  await open("referencia/plugins.md#toolslist-e-toolscall");
  await waitFor(() => expect(inArticle().map((el) => el.textContent)).toContain("tools/list e tools/call"));
});

test("o link para uma âncora marcada na tabela leva até a linha", async () => {
  await open("referencia/api-rest.md#modelos-bloqueados");
  await waitFor(() => expect(inArticle()[0]?.closest("tr")?.textContent ?? "").toContain("/api/blocked-models"));
});

test("a marca de âncora numa tabela não aparece como link bloqueado", async () => {
  await open("referencia/api-rest.md");
  await waitFor(() => expect(document.querySelector("article")!.textContent).toContain("/api/blocked-models"));
  expect(document.querySelector("article")!.textContent).not.toContain("[blocked]");
});

test("a âncora escrita sem acento continua levando à seção", async () => {
  await open("referencia/plugins.md#o-protocolo");
  await waitFor(() => expect(inArticle().map((el) => el.textContent)).toContain("O protocolo"));
});

test("o link para uma seção da própria página leva até ela também na segunda vez", async () => {
  await open("referencia/api-rest.md");
  const link = () => screen.getByRole("button", { name: "bloqueados" });
  await waitFor(() => expect(link()).toBeTruthy());
  fireEvent.click(link());
  await waitFor(() => expect(inArticle()).toHaveLength(1));
  scrolled.length = 0;
  fireEvent.click(link());
  await waitFor(() => expect(inArticle()).toHaveLength(1));
});

test("o guia de chat copia a seção e o pedido escolhido, expande a explicação e abre um guia relacionado", async () => {
  await i18n.changeLanguage("pt-BR");
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
  await open("chat");
  const review = await screen.findByRole("tab", { name: "Revisar" });
  fireEvent.click(review);
  expect(review.getAttribute("aria-selected")).toBe("true");
  fireEvent.click(screen.getByRole("button", { name: "Copiar Pedido para revisar" }));
  expect(writeText).toHaveBeenCalledWith(expect.stringMatching(/^Revise as alterações locais/));
  fireEvent.click(screen.getByRole("button", { name: "Copiar link da seção Onde começa" }));
  expect(writeText).toHaveBeenLastCalledWith("https://pedroluizmossi.github.io/agent-vision/docs/guias/app/chat.html#onde-come%C3%A7a");
  const result = await createAgent().act({ steps: [{ ref: "O que acontece ao enviar?", action: "press" }] });
  expect(result.ok, result.error?.message).toBe(true);
  expect(await screen.findByText(/^O primeiro envio cria o chat na pasta/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: /Abra uma conversa ao lado/ }));
  expect(await screen.findByRole("heading", { level: 1, name: "Painel inferior" })).toBeTruthy();
});

test("a central separa o início do app e abre a categoria do guia escolhido", async () => {
  await i18n.changeLanguage("pt-BR");
  await open("visao-geral");
  expect(screen.getByRole("heading", { level: 1, name: "Visão geral" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Início da documentação" }));
  const card = await screen.findByRole("button", { name: /Divida um trabalho entre vários agents/ });
  const advanced = screen.getByRole("button", { name: "Guia avançado" });
  expect(advanced.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(card);
  await screen.findByRole("heading", { level: 1, name: "Orquestração entre agents" });
  expect(advanced.getAttribute("aria-expanded")).toBe("true");
  fireEvent.click(screen.getByRole("button", { name: "Página anterior" }));
  await screen.findByRole("heading", { level: 1, name: "Documentação do agent-vision" });
  fireEvent.click(screen.getByRole("button", { name: "Página anterior" }));
  await screen.findByRole("heading", { level: 1, name: "Visão geral" });
});

test("a busca destaca palavras sem exigir acentos e abre a seção com o teclado", async () => {
  await i18n.changeLanguage("pt-BR");
  await open("visao-geral");
  const input = screen.getByRole("searchbox");
  fireEvent.change(input, { target: { value: "cinco referencias por mensagem" } });
  const hit = await screen.findByRole("button", { name: /Contexto na mensagem.*cinco/i }, { timeout: 10000 });
  expect(Array.from(hit.querySelectorAll("mark"), (el) => el.textContent)).toContain("referências");
  fireEvent.keyDown(input, { key: "ArrowDown" });
  expect(document.activeElement).toBe(hit);
  fireEvent.keyDown(hit, { key: "Escape" });
  expect(document.activeElement).toBe(input);
  expect(screen.getByDisplayValue("")).toBe(input);
  fireEvent.change(input, { target: { value: "cinco referencias por mensagem" } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(inArticle().some((el) => el.textContent === "Contexto na mensagem")).toBe(true));
  expect(document.activeElement?.textContent).toBe("Contexto na mensagem");
});

test("Mais em expande apenas o guia escolhido", async () => {
  await i18n.changeLanguage("pt-BR");
  await open("chat");
  fireEvent.change(screen.getByRole("searchbox"), { target: { value: "estado" } });
  const more = await screen.findAllByRole("button", { name: /^Mais em / }, { timeout: 10000 });
  expect(more.length).toBeGreaterThan(1);
  const [first, second] = more.map((button) => button.closest("section")!);
  const count = (group: Element) => Array.from(group.querySelectorAll("button"))
    .filter((button) => !button.textContent?.startsWith("Mais em ")).length;
  expect(count(first)).toBe(4);
  fireEvent.click(more[0]);
  expect(count(first)).toBeGreaterThan(4);
  expect(count(second)).toBe(4);
});
