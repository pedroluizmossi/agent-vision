import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { KeymapSettings } from "@/components/KeymapSettings";
import "@/lib/app-actions";
import i18n from "@/lib/i18n";

afterEach(() => {
  vi.useRealTimers();
});

test("Esc depois da primeira tecla cancela a gravação do atalho, sem gravar nada", async () => {
  await i18n.changeLanguage("pt-BR");
  const onChange = vi.fn();
  render(<KeymapSettings value={{}} onChange={onChange} />);
  const record = screen.getByRole("button", { name: "Mudar o atalho de Ir para o quadro" });
  vi.useFakeTimers();
  fireEvent.click(record);
  // Uma tecla solta espera a segunda da sequência; o usuário desiste antes dela.
  fireEvent.keyDown(record, { key: "x" });
  fireEvent.keyDown(record, { key: "Escape" });
  act(() => vi.advanceTimersByTime(2000));
  expect(onChange).not.toHaveBeenCalled();
  expect(record.getAttribute("aria-pressed")).toBe("false");
});
