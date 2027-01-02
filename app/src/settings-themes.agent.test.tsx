import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, expect, test, vi } from "vitest";
import { themeFile, THEME_VARS, type ThemeColors } from "@/lib/package-themes";
import { PALETTES } from "@/lib/palettes";
import { loadUserSettings } from "@/lib/user-settings";
import { renderApp, resetSettingsTest, run, setupDaemon } from "@/test/settings-app";

afterEach(() => {
  resetSettingsTest();
  document.getElementById("av-own-look")?.remove();
});

const colors: ThemeColors = Object.fromEntries(Object.keys(THEME_VARS).map((name) => [name, ["oklch(0.9 0.01 240)", "oklch(0.2 0.02 250)"]]));
const css = () => document.getElementById("av-own-look")?.textContent ?? "";
const root = document.documentElement;

async function openAppearance(settings: object = {}) {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", ...settings }));
  const app = renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Aparência" }));
  return { app, dialog };
}

const openFile = (text: string) => fireEvent.change(document.querySelector('input[accept^="application/json"]')!, { target: { files: [new File([text], "floresta.json", { type: "application/json" })] } });

test("o código e o terminal trocam de cores sem trocar o tema", async () => {
  await openAppearance();
  expect(css()).toBe("");
  const before = root.getAttribute("data-av-look");
  await run({ ref: "Cores do código", action: "setValue", args: ["Nord"] });
  await waitFor(() => expect(css()).toContain(`--av-code-keyword:light-dark(${PALETTES.nord.code.keyword.join(", ")})`));
  expect(css()).not.toContain("--av-ansi-");
  // Quem desenha fora do CSS, como o terminal, se repinta por este aviso.
  expect(root.getAttribute("data-av-look")).not.toBe(before);
  await run({ ref: "Cores do terminal", action: "setValue", args: ["Gruvbox"] });
  await waitFor(() => expect(css()).toContain("--av-ansi-bright-blue:"));
  expect(loadUserSettings()).toMatchObject({ preset: "carbon", codeColors: "nord", terminalColors: "gruvbox" });
});

test("um tema de arquivo abre no editor, vale ao salvar, e remover volta ao padrão", async () => {
  const { dialog, app } = await openAppearance();
  openFile(themeFile({ colors, code: PALETTES.nord.code, style: { shape: "flat" } }));
  const editor = within(await screen.findByRole("dialog", { name: "Criar tema" }));
  expect(editor.getByRole<HTMLInputElement>("textbox", { name: "Nome" }).value).toBe("floresta");
  expect(editor.getByRole("checkbox", { name: /Trazer cores do código/ }).getAttribute("aria-checked")).toBe("true");
  expect(editor.getByRole("checkbox", { name: /Trazer cores do terminal/ }).getAttribute("aria-checked")).toBe("false");
  // Tudo com a mesma cor: a conferência avisa, sem impedir.
  expect(editor.getByText(/estão difíceis de ler/)).toBeTruthy();
  expect(loadUserSettings().myThemes).toEqual([]);
  // O texto do modo claro fica preto.
  fireEvent.click(editor.getByRole("radio", { name: "Claro" }));
  fireEvent.click(within(editor.getByRole("group", { name: "App" })).getByRole("button", { name: "Texto" }));
  const hex = editor.getByRole("textbox", { name: "Código hexadecimal" });
  fireEvent.change(hex, { target: { value: "#000000" } });
  fireEvent.keyDown(hex, { key: "Enter" });
  fireEvent.blur(hex);
  expect(loadUserSettings().myThemes).toEqual([]);
  fireEvent.click(editor.getByRole("button", { name: "Salvar e usar" }));
  await waitFor(() => expect(loadUserSettings().myThemes).toHaveLength(1));
  const [theme] = loadUserSettings().myThemes;
  expect(theme).toMatchObject({ name: "floresta", code: PALETTES.nord.code, style: { shape: "flat" } });
  expect(theme!.colors.foreground).toEqual(["oklch(0 0 0)", "oklch(0.2 0.02 250)"]);
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe(theme!.id));
  expect(css()).toContain(`:root[data-av-preset="${theme!.id}"]`);
  expect(JSON.parse(localStorage.getItem("av.theme")!)).toEqual({ id: theme!.id, colors: theme!.colors });

  // O estilo é só sugerido, e dá para desfazer.
  expect(root.getAttribute("data-av-shape")).toBe("theme");
  fireEvent.click(await dialog.findByRole("button", { name: "Usar o estilo" }));
  await waitFor(() => expect(root.getAttribute("data-av-shape")).toBe("flat"));
  fireEvent.click(dialog.getByRole("button", { name: "Desfazer" }));
  await waitFor(() => expect(root.getAttribute("data-av-shape")).toBe("theme"));

  // Na próxima abertura ele continua.
  app.unmount();
  renderApp();
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe(theme!.id));
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  fireEvent.click(await screen.findByRole("tab", { name: "Aparência" }));
  fireEvent.click(await screen.findByRole("button", { name: "Editar floresta" }));
  fireEvent.click(within(await screen.findByRole("dialog", { name: "Editar tema" })).getByRole("button", { name: "Remover" }));
  await waitFor(() => expect(loadUserSettings()).toMatchObject({ preset: "carbon", myThemes: [] }));
});

test("um arquivo que não é um tema avisa e não muda nada", async () => {
  await openAppearance();
  const error = vi.spyOn(toast, "error");
  openFile('{"colors": {"background": ["red", "blue"]}}');
  await waitFor(() => expect(error).toHaveBeenCalledWith("Este arquivo não é um tema", expect.anything()));
  expect(screen.queryByRole("dialog", { name: "Criar tema" })).toBeNull();
});
