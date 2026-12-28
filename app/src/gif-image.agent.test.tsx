import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { GifImage } from "@/components/GifImage";
import "@/lib/i18n";

function makeGifBlob(delaysCs: number[]): Blob {
  const out: number[] = [0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 2, 0, 2, 0, 0, 0, 0];
  for (const cs of delaysCs) {
    out.push(0x21, 0xf9, 0x04, 0x00, cs & 0xff, (cs >> 8) & 0xff, 0x00, 0x00);
    out.push(0x2c, 0, 0, 0, 0, 2, 0, 2, 0, 0x00, 0x02, 0x01, 0x00, 0x00);
  }
  out.push(0x3b);
  return new Blob([new Uint8Array(out)], { type: "image/gif" });
}

function loadImg(img: HTMLImageElement) {
  Object.defineProperty(img, "complete", { value: true, configurable: true });
  Object.defineProperty(img, "naturalWidth", { value: 640, configurable: true });
  Object.defineProperty(img, "naturalHeight", { value: 360, configurable: true });
  fireEvent.load(img);
}

describe("GifImage", () => {
  const drawImage = vi.fn();

  beforeEach(() => {
    vi.useFakeTimers();
    drawImage.mockClear();
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
      drawImage,
    } as unknown as CanvasRenderingContext2D);
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  test("toca algumas voltas do GIF animado, pausa desmontando o img e permite tocar de novo", async () => {
    const blob = makeGifBlob([100, 100]); // 2 s por volta -> 4 s (2 voltas)
    const { container } = render(
      <GifImage
        src="blob:animado"
        blob={blob}
        alt="Arrastar abas"
        renderTrigger={(media) => <button type="button">{media}</button>}
      />,
    );

    // Espera a leitura assíncrona do blob.
    await act(async () => { await Promise.resolve(); await Promise.resolve(); });

    const img = container.querySelector("img")!;
    expect(img).not.toBeNull();
    act(() => loadImg(img));

    // Ainda tocando antes de completar as 2 voltas.
    const toggle = screen.getByRole("button", { name: /Pausar GIF|Pause GIF/i });
    expect(toggle.getAttribute("aria-pressed")).toBe("true");
    act(() => { vi.advanceTimersByTime(3900); });
    expect(container.querySelector("img")).not.toBeNull();

    // Ao fim das 2 voltas, congela no canvas e desmonta o <img>.
    act(() => { vi.advanceTimersByTime(150); });
    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelector("canvas")?.classList.contains("hidden")).toBe(false);
    expect(drawImage).toHaveBeenCalled();

    // Clicar em reproduzir volta a montar o <img> e pausa de novo depois de 2 voltas.
    const play = screen.getByRole("button", { name: /Reproduzir GIF|Play GIF/i });
    fireEvent.click(play);
    expect(container.querySelector("img")).not.toBeNull();
    act(() => { vi.advanceTimersByTime(4000); });
    expect(container.querySelector("img")).toBeNull();
  });

  test("não mostra controle de GIF para PNG nem para GIF estático de um quadro", async () => {
    const png = new Blob([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], { type: "image/png" });
    const staticGif = makeGifBlob([10]);
    const { rerender } = render(
      <GifImage src="blob:png" blob={png} alt="Foto" renderTrigger={(m) => <button type="button">{m}</button>} />,
    );
    await act(async () => { await Promise.resolve(); });
    expect(screen.queryByRole("button", { name: /GIF/i })).toBeNull();

    rerender(
      <GifImage src="blob:static" blob={staticGif} alt="Estático" renderTrigger={(m) => <button type="button">{m}</button>} />,
    );
    await act(async () => { await Promise.resolve(); await Promise.resolve(); });
    expect(screen.queryByRole("button", { name: /GIF/i })).toBeNull();
  });

  test("pausa quando sai da tela e não gasta as voltas iniciais fora do viewport", async () => {
    let notify: IntersectionObserverCallback | undefined;
    vi.stubGlobal("IntersectionObserver", class {
      constructor(cb: IntersectionObserverCallback) { notify = cb; }
      observe() {}
      unobserve() {}
      disconnect() {}
    });

    const blob = makeGifBlob([100, 100]); // 4 s
    const { container } = render(
      <GifImage src="blob:scroll" blob={blob} alt="Scroll" renderTrigger={(m) => <button type="button">{m}</button>} />,
    );
    await act(async () => { await Promise.resolve(); await Promise.resolve(); });
    act(() => loadImg(container.querySelector("img")!));

    // Saiu da tela: desmonta o <img> imediatamente.
    act(() => notify?.([{ isIntersecting: false } as IntersectionObserverEntry], {} as IntersectionObserver));
    expect(container.querySelector("img")).toBeNull();

    // Passam 10 s fora da tela: não gastou a reprodução.
    act(() => { vi.advanceTimersByTime(10_000); });

    // Voltou para a tela: toca as 2 voltas e só então pausa.
    act(() => notify?.([{ isIntersecting: true } as IntersectionObserverEntry], {} as IntersectionObserver));
    expect(container.querySelector("img")).not.toBeNull();
    act(() => { vi.advanceTimersByTime(4000); });
    expect(container.querySelector("img")).toBeNull();
  });
});
