import { render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { lazyScreen, preloadScreens } from "@/lib/lazy-screen";

const Tela = ({ nome }: { nome: string }) => <p>Tela {nome}</p>;

test("a tela pré-carregada entra direto, e a pesada só carrega ao abrir", async () => {
  const light = vi.fn(async () => Tela);
  const broken = vi.fn(async (): Promise<typeof Tela> => { throw new Error("sem rede"); });
  const heavy = vi.fn(async () => Tela);
  lazyScreen(broken, { fallback: "Carregando" });
  const Light = lazyScreen(light, { fallback: "Carregando" });
  const Heavy = lazyScreen(heavy, { fallback: "Carregando", preload: false });
  // A que falha não impede as seguintes.
  await preloadScreens();
  expect(light).toHaveBeenCalledTimes(1);
  expect(heavy).not.toHaveBeenCalled();

  render(<Light nome="leve" />);
  expect(screen.getByText("Tela leve")).toBeTruthy();
  expect(screen.queryByText("Carregando")).toBeNull();

  render(<Heavy nome="pesada" />);
  expect(screen.getByText("Carregando")).toBeTruthy();
  expect(await screen.findByText("Tela pesada")).toBeTruthy();
});
