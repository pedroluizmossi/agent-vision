import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { ImageGallery, ImageViewer, inOrder, useViewerImage, zoomAt } from "@/components/ImageViewer";
import { Transcript } from "@/components/Transcript";
import i18n from "@/lib/i18n";
import { UserSettingsContext } from "@/lib/settings-context";
import { createTranscript } from "@/lib/transcript";
import { DEFAULT_SETTINGS } from "@/lib/user-settings";

const png = () => new Blob(["png"], { type: "image/png" });
beforeEach(async () => { await i18n.changeLanguage("pt-BR"); });
afterEach(() => vi.restoreAllMocks());

const image = (key: string) => ({ key, name: key });

test("a sequência segue a página: a imagem que só se conhece na tela entra depois da que a antecede", () => {
  const known = ["a", "b", "c", "b"].map(image);
  const added = new Map(["x", "y", "z"].map((key) => [key, image(key)]));
  const keys = (onScreen: string[]) => inOrder(known, added, onScreen).map((i) => i.key).join("");
  expect(keys([])).toBe("abc");
  // A `a` ficou acima do que a conversa desenhou.
  expect(keys(["b", "x", "y", "c", "z"])).toBe("abxycz");
  expect(keys(["x", "b"])).toBe("axbc");
  expect(inOrder([], added, ["y", "x", "nada"]).map((i) => i.key).join("")).toBe("yx");
});

test("o zoom mantém o ponto sob o ponteiro, não deixa a imagem sair da tela e volta a caber", () => {
  const natural = { width: 2000, height: 1000 };
  const stage = { width: 1000, height: 800 };
  const view = zoomAt(null, 0.5, 1, natural, stage, { x: 200, y: 0 })!;
  // O ponto a 200 px do centro estava a 400 px naturais dele: continua sob o ponteiro no tamanho real.
  expect(view).toEqual({ scale: 1, x: -200, y: 0 });
  expect(zoomAt(view, 0.5, 1, natural, stage, { x: 5000, y: 0 })!.x).toBeGreaterThanOrEqual(-500);
  expect(zoomAt(null, 0.5, 100, natural, stage)!.scale).toBe(8);
  expect(zoomAt(view, 0.5, 0.2, natural, stage)).toBeNull();
});

test("a galeria da conversa junta a imagem do usuário e a da ferramenta, com o nome do arquivo", async () => {
  vi.spyOn(api, "attachmentBlob").mockImplementation(async () => png());
  const ts = "2026-12-01T00:00:00Z";
  const events = [
    { seq: 1, ts, type: "user_message", text: "compare", attachments: [{ name: `${"a".repeat(32)}-meu print.png`, mime: "image/png", path: "/d/x.png" }] },
    { seq: 2, ts, type: "tool_call", id: "r", name: "Read", input: { file_path: "/r/mapa.png" } },
    { seq: 3, ts, type: "tool_result", id: "r", output: "", is_error: false, images: [{ name: `${"b".repeat(32)}-ferramenta.png`, mime: "image/png" }] },
  ];
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <UserSettingsContext value={DEFAULT_SETTINGS}>
        <Transcript messages={createTranscript().update(events as never)} running={false} taskId="t1" />
      </UserSettingsContext>
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Ver meu print.png" }));
  const viewer = within(await screen.findByRole("dialog", { name: "Imagem 1 de 2" }));
  expect(viewer.getByText("meu print.png")).toBeTruthy();
  expect(viewer.getByText("1 de 2")).toBeTruthy();
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "ArrowRight" });
  expect(within(await screen.findByRole("dialog", { name: "Imagem 2 de 2" })).getByText("mapa.png")).toBeTruthy();
});

test("sozinha, a imagem não tem setas nem contagem; copia, salva e fecha, e o clique fora dela também fecha", async () => {
  const client = new QueryClient();
  const moved = vi.fn();
  render(<QueryClientProvider client={client}><ImageViewer images={[{ key: "a", name: "tela.png", blob: png() }]} at={0} onMove={moved} /></QueryClientProvider>);
  const dialog = await screen.findByRole("dialog", { name: "tela.png" });
  const viewer = within(dialog);
  expect(viewer.queryByRole("button", { name: "Próxima imagem" })).toBeNull();
  await waitFor(() => expect(viewer.getByRole("button", { name: "Copiar imagem" })).toHaveProperty("disabled", false));
  expect(viewer.getByRole("button", { name: "Salvar imagem…" })).toHaveProperty("disabled", false);
  // No jsdom a imagem mede zero: qualquer clique longe da origem é fora dela.
  const stage = (await viewer.findByAltText("tela.png")).closest(".touch-none")!;
  // Arrastar não fecha.
  fireEvent.pointerDown(stage, { button: 0, clientX: 300, clientY: 300 });
  fireEvent.pointerMove(stage, { clientX: 340, clientY: 300 });
  fireEvent.pointerUp(stage, { clientX: 340, clientY: 300 });
  expect(moved).not.toHaveBeenCalled();
  fireEvent.pointerDown(stage, { button: 0, clientX: 300, clientY: 300 });
  fireEvent.pointerUp(stage, { clientX: 300, clientY: 300 });
  expect(moved).toHaveBeenCalledExactlyOnceWith(null);
});

test("a imagem sem nome é salva com a extensão do que ela é", async () => {
  const saved: string[] = [];
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) { saved.push(this.download); });
  render(<QueryClientProvider client={new QueryClient()}><ImageViewer images={[{ key: "a", blob: new Blob(["x"], { type: "image/jpeg" }) }]} at={0} onMove={() => {}} /></QueryClientProvider>);
  const save = await screen.findByRole("button", { name: "Salvar imagem…" });
  await waitFor(() => expect(save).toHaveProperty("disabled", false));
  fireEvent.click(save);
  expect(saved).toEqual(["imagem.jpg"]);
});

test("fora de uma galeria a imagem abre sozinha; dentro dela, com as outras", async () => {
  function Thumb({ name }: { name: string }) {
    const { open, viewerKey, viewer } = useViewerImage({ name });
    return <><button type="button" data-viewer-key={viewerKey} onClick={open}>{name}</button>{viewer}</>;
  }
  const wrap = (node: React.ReactNode) => <QueryClientProvider client={new QueryClient()}>{node}</QueryClientProvider>;
  const { unmount } = render(wrap(<><Thumb name="a" /><Thumb name="b" /></>));
  fireEvent.click(screen.getByText("b"));
  expect(await screen.findByRole("dialog", { name: "b" })).toBeTruthy();
  unmount();
  render(wrap(<ImageGallery><Thumb name="a" /><Thumb name="b" /></ImageGallery>));
  fireEvent.click(screen.getByText("b"));
  expect(await screen.findByRole("dialog", { name: "Imagem 2 de 2" })).toBeTruthy();
});
