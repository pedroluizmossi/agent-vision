import { expect, test } from "vitest";
import i18n from "@/lib/i18n";
import { bytes, cost, money, percent } from "@/lib/format";

const plain = (text: string | null) => text?.replace(/ /g, " ");

test("custos usam dois decimais e só abaixo de um centavo ganham mais casas", async () => {
  await i18n.changeLanguage("pt-BR");
  expect(plain(cost(0.37))).toBe("US$ 0,37");
  expect(plain(cost(0.156))).toBe("US$ 0,16");
  expect(plain(cost(0.04))).toBe("US$ 0,04");
  expect(plain(cost(12.5))).toBe("US$ 12,50");
  expect(plain(cost(0))).toBe("US$ 0,00");
  // Um custo pequeno não vira zero.
  expect(plain(cost(0.004))).toBe("US$ 0,004");
  expect(plain(cost(0.00042))).toBe("US$ 0,0004");
  expect(plain(cost(0.007))).toBe("US$ 0,01");
  expect(cost(null)).toBeNull();
  expect(plain(money(0.004))).toBe("US$ 0,004");
  expect(plain(money(1234.5))).toBe("US$ 1.234,50");

  await i18n.changeLanguage("en");
  expect(cost(0.156)).toBe("$0.16");
  expect(cost(0.004)).toBe("$0.004");
});

test("memória e CPU seguem o idioma ativo; CPU passa de 100% com vários núcleos", async () => {
  await i18n.changeLanguage("pt-BR");
  expect(plain(bytes(1_234_000_000))).toBe("1,2 GB");
  expect(plain(bytes(130_000_000))).toBe("130 MB");
  expect(plain(percent(2.46))).toBe("2,5%");
  expect(plain(percent(35.4))).toBe("35%");
  expect(plain(percent(150))).toBe("150%");
  expect(plain(percent(0))).toBe("0%");

  await i18n.changeLanguage("en");
  expect(bytes(1_234_000_000)).toBe("1.2 GB");
  expect(percent(2.46)).toBe("2.5%");
});
