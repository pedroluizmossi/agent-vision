import { render, screen } from "@testing-library/react";
import { Component, type ReactNode } from "react";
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

test("a tela que falhou ao carregar tenta de novo quando é aberta outra vez", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  class Boundary extends Component<{ children: ReactNode }> {
    state = { failed: false };
    static getDerivedStateFromError() { return { failed: true }; }
    render() { return this.state.failed ? "Falhou" : this.props.children; }
  }
  const load = vi.fn(async () => Tela).mockRejectedValueOnce(new Error("sem rede"));
  const Late = lazyScreen(load, { fallback: "Carregando", preload: false });
  const first = render(<Boundary><Late nome="a" /></Boundary>);
  expect(await screen.findByText("Falhou")).toBeTruthy();
  first.unmount();
  render(<Boundary><Late nome="b" /></Boundary>);
  expect(await screen.findByText("Tela b")).toBeTruthy();
  expect(load).toHaveBeenCalledTimes(2);
});
