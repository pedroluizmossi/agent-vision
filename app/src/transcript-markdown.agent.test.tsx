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
