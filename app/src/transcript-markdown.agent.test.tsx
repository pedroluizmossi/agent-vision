import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { Transcript } from "@/components/Transcript";
import i18n from "@/lib/i18n";
import { createTranscript } from "@/lib/transcript";

test("libera copiar e baixar o bloco que chegou com a conversa aberta", async () => {
  await i18n.changeLanguage("pt-BR");
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  const transcript = createTranscript();
  const { rerender } = render(<Transcript messages={[]} running />);
  const messages = transcript.update([{
    seq: 1, ts: "2026-12-01T00:00:00Z", type: "message", text: "```text\npedido original\n```",
  }]);
  rerender(<Transcript messages={messages} running={false} />);
  const copy = await screen.findByRole<HTMLButtonElement>("button", { name: "Copiar código" });
  await waitFor(() => expect(copy.disabled).toBe(false));
  const download = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
  try {
    fireEvent.click(screen.getByRole("button", { name: "Baixar arquivo" }));
    expect(download).toHaveBeenCalledOnce();
  } finally {
    download.mockRestore();
  }
  fireEvent.click(copy);
  expect(writeText).toHaveBeenCalledWith("pedido original\n");
});

test("o clique direito sobre código só copia o trecho e preserva a seleção nativa", async () => {
  await i18n.changeLanguage("pt-BR");
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  const messages = createTranscript().update([{
    seq: 1, ts: "2026-12-01T00:00:00Z", type: "message", text: "Exemplo\n\n```text\nlinha única\n```",
  }]);
  render(<Transcript messages={messages} running={false} />);
  const pre = (await screen.findByText("linha única")).closest("pre")!;
  const selection = window.getSelection()!;
  selection.selectAllChildren(pre);
  expect(fireEvent.contextMenu(pre)).toBe(true);
  expect(screen.queryByRole("menu")).toBeNull();
  selection.removeAllRanges();
  fireEvent.contextMenu(pre);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Copiar" }));
  expect(writeText).toHaveBeenCalledWith(pre.textContent);
});

test("a conversa mostra controles de diagrama para Mermaid e mantém os demais blocos como código", async () => {
  await i18n.changeLanguage("pt-BR");
  const messages = createTranscript().update([{
    seq: 1, ts: "2026-12-01T00:00:00Z", type: "message",
    text: "```mermaid\nflowchart LR\n A --> B\n```\n\n```text\ntexto comum\n```",
  }]);
  render(<Transcript messages={messages} running={false} />);
  expect(await screen.findByRole("button", { name: "Ver em tela cheia" })).toBeTruthy();
  expect(screen.getByText("texto comum").closest("pre")).toBeTruthy();
});

test("a tabela aparece inteira na conversa, e a tela cheia abre e fecha com Esc", async () => {
  await i18n.changeLanguage("pt-BR");
  const messages = createTranscript().update([{
    seq: 1, ts: "2026-12-01T00:00:00Z", type: "message", text: "| CLI | Protocolo |\n|---|---|\n| Codex | JSON-RPC |",
  }]);
  render(<Transcript messages={messages} running={false} />);
  const table = await screen.findByRole("table");
  expect(table.parentElement!.style.maxHeight).toBe("");
  fireEvent.click(screen.getByRole("button", { name: "Ver em tela cheia" }));
  const full = await screen.findByRole("dialog", { name: "Ver em tela cheia" });
  expect(full.textContent).toContain("JSON-RPC");
  fireEvent.keyDown(full, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});
