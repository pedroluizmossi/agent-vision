import { afterEach, expect, test, vi } from "vitest";
import i18n, { applyLanguage } from "./i18n";
import { cost, relative } from "./format";

afterEach(() => {
  vi.restoreAllMocks();
  applyLanguage("en");
});

test("idioma do sistema usa português quando disponível e inglês como fallback", () => {
  vi.spyOn(navigator, "language", "get").mockReturnValue("pt-BR");
  applyLanguage("system");
  expect(i18n.t("settings.title")).toBe("Configurações");
  expect(document.documentElement.lang).toBe("pt-BR");
  vi.spyOn(navigator, "language", "get").mockReturnValue("fr-FR");
  applyLanguage("system");
  expect(i18n.t("settings.title")).toBe("Settings");
  expect(document.documentElement.lang).toBe("en");
  expect(i18n.getFixedT("fr")("settings.title")).toBe("Settings");
});

test("formatação acompanha o idioma ativo", () => {
  const now = Date.parse("2026-11-24T12:00:00Z");
  const timestamp = "2026-11-24T11:58:00Z";
  applyLanguage("en");
  expect(relative(timestamp, now)).toBe(new Intl.RelativeTimeFormat("en", { numeric: "auto", style: "short" }).format(-2, "minute"));
  applyLanguage("pt-BR");
  expect(relative(timestamp, now)).toBe(new Intl.RelativeTimeFormat("pt-BR", { numeric: "auto", style: "short" }).format(-2, "minute"));
  expect(cost(1.5)).toBe(new Intl.NumberFormat("pt-BR", { style: "currency", currency: "USD", minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(1.5));
});
