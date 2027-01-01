import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { ToolEdit, isEditPreview } from "@/components/EditPreview";
import i18n from "@/lib/i18n";
import { toolPreview } from "@/lib/permissions";

const IN_INPUT = /o resto está na entrada/;
const STORED = "Mostrando o começo: o arquivo tinha 3.000 linhas, e a conversa só guarda a primeira parte.";

test("o aviso do corte diz se o resto está na entrada da ferramenta ou se a conversa só guarda o começo", async () => {
  await i18n.changeLanguage("pt-BR");
  const show = (...args: Parameters<typeof toolPreview>) => {
    const preview = toolPreview(...args);
    if (!isEditPreview(preview)) throw new Error("não é uma edição");
    return render(<ToolEdit preview={preview} bare />);
  };
  const input = (lines: number) => ({ file_path: "/p/a.txt", content: "x\n".repeat(lines) });
  const full = { chars: 90_000, lines: 3000 };

  // Só o limite de linhas da conversa cortou.
  const byLines = show("Write", input(500));
  expect(screen.getByText(IN_INPUT)).toBeTruthy();
  byLines.unmount();

  const stored = show("Write", input(5), undefined, full);
  expect(screen.getByText(STORED)).toBeTruthy();
  expect(screen.queryByText(IN_INPUT)).toBeNull();
  stored.unmount();

  // Por cima de um arquivo que já existia, aparece o diff: a entrada também só tem o começo.
  const diff = (lines: number) => ({ added: lines, removed: 0, diff: "+x\n".repeat(lines) });
  const overwritten = show("Write", input(5), diff(500), full);
  expect(screen.getByText(STORED)).toBeTruthy();
  overwritten.unmount();
  show("Write", input(5), diff(5), full);
  expect(screen.queryByText(/Mostrando o começo/)).toBeNull();
});
