import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { openSettings, openTab, resetSettingsTest } from "@/test/settings-app";

afterEach(resetSettingsTest);

const shortcuts = () => within(screen.getByRole("navigation", { name: "Blocos desta página" }));
const names = () => shortcuts().getAllByRole("button").map((button) => button.textContent);

test("os atalhos do alto listam os blocos com a contagem e levam a página e o foco ao título", async () => {
  await openSettings();
  openTab("Conversa");
  expect(names()).toEqual(["Escrever2", "Ler5"]);
  const scroll = vi.spyOn(Element.prototype, "scrollIntoView");
  fireEvent.click(shortcuts().getByRole("button", { name: /^Ler/ }));
  const title = screen.getByRole("heading", { name: "Ler" });
  expect(document.activeElement).toBe(title);
  expect(title.querySelector("svg")?.getAttribute("aria-hidden")).toBe("true");
  expect(scroll.mock.contexts[0]).toBe(title.closest("section"));
  expect(scroll).toHaveBeenCalledWith({ block: "start", behavior: "smooth" });
  // O mapa de impacto divide o alto com os atalhos.
  expect(document.querySelector("[data-impact-map]")).toBeTruthy();

  // Com um bloco só não há atalhos, e a página Voz também não mostra o mapa.
  openTab("Voz");
  expect(screen.getByRole("switch", { name: "Ditado por voz" })).toBeTruthy();
  expect(screen.queryByRole("navigation", { name: "Blocos desta página" })).toBeNull();
  expect(document.querySelector("[data-impact-map]")).toBeNull();
});

test("a contagem só tem o que aparece, e reduzir animações tira a rolagem suave", async () => {
  await openSettings();
  openTab("Aparência");
  openTab("Layout e movimento");
  expect(names()).toContain("Abas e faixas4");
  fireEvent.click(screen.getByRole("switch", { name: "Barra de abas" }));
  await waitFor(() => expect(names()).toContain("Abas e faixas2"));
  fireEvent.click(within(screen.getByRole("radiogroup", { name: "Reduzir animações" })).getByRole("radio", { name: "Sempre" }));
  const scroll = vi.spyOn(Element.prototype, "scrollIntoView");
  fireEvent.click(shortcuts().getByRole("button", { name: /^Animações/ }));
  expect(scroll).toHaveBeenCalledWith({ block: "start", behavior: "auto" });
});

test("um bloco de um painel só usa o título do painel, e um bloco de vários mostra os dois", async () => {
  await openSettings();
  openTab("App");
  // A renderização gráfica só existe no app do Linux e fica fora da conta.
  expect(names()).toContain("Computador2");
  expect(screen.getByRole("heading", { name: "Computador" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Sono do computador" })).toBeTruthy();
  openTab("Sistema");
  openTab("Limites");
  expect(names()).toEqual(["Limite de CPU e memória1", "Subtarefas e esperas1"]);
  expect(screen.queryByRole("heading", { name: "Subtarefas e esperas" })).toBeNull();
});

test("Ir para abre a página e leva ao bloco achado pela busca", async () => {
  await openSettings();
  const search = screen.getByRole("searchbox", { name: "Buscar nas configurações" });
  fireEvent.change(search, { target: { value: "microfone" } });
  const places = () => within(screen.getByRole("list", { name: "Ir para" }));
  fireEvent.click(places().getByRole("button", { name: "Voz Conversa" }));
  expect(screen.getByRole("tab", { name: "Voz" }).getAttribute("aria-selected")).toBe("true");
  expect((search as HTMLInputElement).value).toBe("");

  fireEvent.change(search, { target: { value: "mascotes" } });
  fireEvent.click(places().getByRole("button", { name: "Mascotes Conversa › Ajudas e mascotes" }));
  expect(screen.getByRole("tab", { name: "Ajudas e mascotes" }).getAttribute("aria-selected")).toBe("true");
  await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("heading", { name: "Mascotes" })));
});
