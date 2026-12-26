import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { Markdown } from "@/components/Content";
import i18n from "@/lib/i18n";

const URL = "https://github.com/dono/app/pull/36";
afterEach(() => { Reflect.deleteProperty(window, "__TAURI__"); vi.restoreAllMocks(); });

test("no desktop, o link do Markdown vai ao navegador do sistema, sem abrir outra janela do app", async () => {
  await i18n.changeLanguage("pt-BR");
  const invoke = vi.fn().mockResolvedValue(undefined);
  Object.assign(window, { __TAURI__: { core: { invoke } } });
  const popup = vi.spyOn(window, "open").mockReturnValue(null);
  render(<Markdown text={`Veja o [PR](${URL}).`} />);
  fireEvent.click(await screen.findByRole("button", { name: "PR" }));

  const dialog = await screen.findByRole("dialog", { name: "Abrir link externo?" });
  expect(dialog.textContent).toContain(URL);
  expect(dialog.closest("p")).toBeNull();
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Abrir link" }));

  expect(invoke).toHaveBeenCalledExactlyOnceWith("open_url", { url: URL });
  expect(popup).not.toHaveBeenCalled();
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

test("dentro de outro diálogo, a confirmação abre nele, e fechar não abre o link", async () => {
  await i18n.changeLanguage("pt-BR");
  const popup = vi.spyOn(window, "open").mockReturnValue(null);
  render(<div role="dialog" aria-label="Item"><Markdown text={`Veja o [PR](${URL}).`} /></div>);
  const link = await screen.findByRole("button", { name: "PR" });
  link.focus();
  fireEvent.click(link);
  const dialog = await screen.findByRole("dialog", { name: "Abrir link externo?" });
  expect(dialog.parentElement?.closest('[role="dialog"]')?.getAttribute("aria-label")).toBe("Item");
  fireEvent.click(screen.getByRole("button", { name: "Fechar" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Abrir link externo?" })).toBeNull());
  expect(popup).not.toHaveBeenCalled();
});
