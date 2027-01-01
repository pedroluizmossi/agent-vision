import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Dialog, DialogContent } from "@ui-sdk/react/dialog";
import { afterEach, expect, test, vi } from "vitest";
import DocsLibrary from "@/docs/DocsLibrary";

const scrolled: Element[] = [];
const original = Element.prototype.scrollIntoView;
afterEach(() => {
  cleanup();
  scrolled.length = 0;
  Element.prototype.scrollIntoView = original;
});

async function open(topic: string) {
  Element.prototype.scrollIntoView = vi.fn(function (this: Element) { scrolled.push(this); });
  const view = render(
    <QueryClientProvider client={new QueryClient()}>
      <Dialog open>
        <DialogContent>
          <DocsLibrary initial={topic} />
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
