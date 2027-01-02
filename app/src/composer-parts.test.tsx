import { act, fireEvent, render, renderHook, screen, waitFor } from "@testing-library/react";
import { useMemo, useState } from "react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Attachment } from "@/api";
import { useAttachmentDraft, useHistoryKeys } from "@/components/ComposerParts";
import { useSlashCommands } from "@/components/SlashCommandPicker";
import i18n from "@/lib/i18n";

beforeEach(async () => void (await i18n.changeLanguage("pt-BR")));

const image = (name: string) => new File(["x"], name, { type: "image/png" });

function Field({ history }: { history: string[] }) {
  const [text, setText] = useState("");
  const keys = useHistoryKeys(useMemo(() => history.map((text) => ({ text })), [history]), text, setText);
  return (
    <>
      <textarea aria-label="Mensagem" value={text} onChange={(e) => keys.onChange(e.target.value)} onKeyDown={keys.onKeyDown} />
      <button type="button" onClick={() => setText("")}>Limpar</button>
    </>
  );
}

test("↑ começa do pedido mais novo quando o texto do histórico saiu do campo por fora", () => {
  const { rerender } = render(<Field history={["novo", "velho"]} />);
  const field = screen.getByRole("textbox") as HTMLTextAreaElement;
  const up = () => {
    field.setSelectionRange(0, 0);
    fireEvent.keyDown(field, { key: "ArrowUp" });
  };
  up();
  up();
  expect(field.value).toBe("velho");
  fireEvent.click(screen.getByRole("button", { name: "Limpar" }));
  // Outro chat no mesmo campo, com o histórico dele.
  rerender(<Field history={["outro novo", "outro velho"]} />);
  up();
  expect(field.value).toBe("outro novo");
});

/** O campo com imagens, com os envios sob controle do teste. */
function attachments() {
  const uploads: { resolve: (saved: Attachment) => void; reject: (e: Error) => void }[] = [];
  const hook = renderHook(() => {
    const [text, setText] = useState("");
    const draft = useAttachmentDraft(() => new Promise<Attachment>((resolve, reject) => uploads.push({ resolve, reject })), false, undefined, { text, setText });
    return { text, draft };
  });
  return { uploads, result: hook.result };
}

test("duas imagens que falham juntas tiram os dois marcadores do texto", async () => {
  const { uploads, result } = attachments();
  act(() => result.current.draft.addFiles([image("a.png"), image("b.png")]));
  expect(result.current.text).toContain("[Imagem 2]");
  await act(async () => uploads.forEach((upload) => upload.reject(new Error("sem espaço"))));
  expect(result.current.draft.pending).toEqual([]);
  expect(result.current.text.trim()).toBe("");
});

test("imagens que entram antes de a tela redesenhar ganham números diferentes", () => {
  const { result } = attachments();
  act(() => {
    result.current.draft.addFiles([image("a.png")]);
    result.current.draft.addFiles([image("b.png")]);
  });
  expect(result.current.text).toContain("[Imagem 1]");
  expect(result.current.text).toContain("[Imagem 2]");
});

function Commands() {
  const [text, setText] = useState("");
  const slash = useSlashCommands("codex", [{ name: "compact", skill: false }, { name: "review", skill: false }], text, setText, undefined, document.body);
  return (
    <>
      <button type="button" onClick={slash.show}>Comandos</button>
      {slash.picker}
    </>
  );
}

test("o menu de comandos aberto de novo não guarda a busca anterior", async () => {
  vi.spyOn(HTMLElement.prototype, "scrollIntoView").mockImplementation(() => {});
  render(<Commands />);
  const open = async () => {
    fireEvent.click(screen.getByRole("button", { name: "Comandos", hidden: true }));
    return screen.findByRole("combobox");
  };
  const search = await open();
  fireEvent.input(search, { target: { value: "rev" } });
  await waitFor(() => expect(screen.queryByText("/compact")).toBeNull());
  fireEvent.click(screen.getByText("/review"));
  await waitFor(() => expect(screen.queryByRole("combobox")).toBeNull());
  expect((await open() as HTMLInputElement).value).toBe("");
  expect(screen.getByText("/compact")).toBeTruthy();
});
