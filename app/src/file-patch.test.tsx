import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, expect, test } from "vitest";
import { FilePatch } from "@/components/FilePatch";
import i18n from "@/lib/i18n";
import type { ReviewComment } from "@/lib/review-comments";

beforeEach(async () => void (await i18n.changeLanguage("pt-BR")));

let saved: ReviewComment[] = [];
function Patch({ text }: { text: string }) {
  const [comments, setComments] = useState<ReviewComment[]>([]);
  saved = comments;
  return <FilePatch text={text} commenting={{ path: "a.ts", comments, onChange: setComments }} />;
}

const patch = "@@ -1,2 +1,3 @@\n um\n+dois\n tres\n";
const write = (text: string) => fireEvent.input(screen.getByRole("textbox"), { target: { value: text } });

test("clicar de novo na linha, ou em outra, não apaga o comentário começado", () => {
  render(<Patch text={patch} />);
  fireEvent.click(screen.getByRole("button", { name: "Comentar a linha 2" }));
  write("renomeie isto");
  fireEvent.click(screen.getByRole("button", { name: "Comentar a linha 2" }));
  expect(screen.getByRole<HTMLTextAreaElement>("textbox").value).toBe("renomeie isto");
  fireEvent.click(screen.getByRole("button", { name: "Comentar a linha 3" }));
  expect(screen.getByRole<HTMLTextAreaElement>("textbox").value).toBe("renomeie isto");
  fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
  fireEvent.click(screen.getByRole("button", { name: "Comentar a linha 1" }));
  expect(screen.getByRole<HTMLTextAreaElement>("textbox").value).toBe("");
});

test("o patch que muda enquanto se escreve não leva o comentário para outra linha", () => {
  const { rerender } = render(<Patch text={patch} />);
  fireEvent.click(screen.getByRole("button", { name: "Comentar a linha 2" }));
  write("renomeie isto");
  rerender(<Patch text={"@@ -1,2 +1,4 @@\n+zero\n um\n+dois\n tres\n"} />);
  fireEvent.click(screen.getByRole("button", { name: "Adicionar comentário" }));
  expect(saved).toEqual([{ path: "a.ts", line: 3, kind: "add", code: "+dois", text: "renomeie isto" }]);
});
