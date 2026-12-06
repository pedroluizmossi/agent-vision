import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createAgent } from "@ui-sdk/react/agent";
import { act, useState, type ReactNode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Avatar } from "@/api";
import { AvatarButton, AvatarPicker } from "@/components/AvatarPicker";
import { EntityAvatar } from "@/components/EntityAvatar";
import i18n from "@/lib/i18n";

function wrap(node: ReactNode) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={client}>{node}</QueryClientProvider>);
}

function Harness({ initial = null, onChange }: { initial?: Avatar | null; onChange: (a: Avatar | null) => void }) {
  const [value, setValue] = useState<Avatar | null>(initial);
  return (
    <AvatarPicker
      value={value}
      name="Revisor"
      onChange={(next) => {
        setValue(next);
        onChange(next);
      }}
    />
  );
}

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
});
afterEach(() => vi.restoreAllMocks());

test("sem avatar, mostra a arte padrão do nome, decorativa", () => {
  const { container } = wrap(<EntityAvatar name="Revisor" size="lg" />);
  const avatar = container.querySelector("[data-av-avatar]")!;
  expect(avatar.getAttribute("data-av-avatar")).toBe("art");
  expect(avatar.getAttribute("aria-hidden")).toBe("true");
  expect(avatar.querySelector("svg")).toBeTruthy();
  expect(avatar.className).toContain("size-12");
  expect(avatar.className).not.toContain("rounded-full");
});

test("imagem enviada vem do daemon e, se sumiu, cai na arte padrão", async () => {
  vi.stubGlobal("URL", Object.assign(URL, { createObjectURL: () => "blob:x", revokeObjectURL: () => {} }));
  const blob = vi.spyOn(api, "avatarBlob").mockResolvedValue(new Blob(["png"], { type: "image/png" }));
  const { container, unmount } = wrap(<EntityAvatar avatar={{ kind: "image", id: "img-1" }} name="Revisor" />);
  await waitFor(() => expect(container.querySelector("img")?.getAttribute("src")).toBe("blob:x"));
  expect(blob).toHaveBeenCalledWith("img-1");
  unmount();

  vi.spyOn(api, "avatarBlob").mockRejectedValue(new Error("imagem de avatar não encontrada"));
  const gone = wrap(<EntityAvatar avatar={{ kind: "image", id: "img-2" }} name="Revisor" />);
  await waitFor(() => expect(gone.container.querySelector('[data-av-avatar="art"]')).toBeTruthy());
});

test("o seletor escolhe uma arte, um ícone com cor e volta ao padrão", async () => {
  const onChange = vi.fn();
  wrap(<Harness onChange={onChange} />);
  expect(screen.getByText("Sem escolha: a arte sai do nome.")).toBeTruthy();

  const arts = screen.getByRole("radiogroup", { name: "Artes" });
  fireEvent.click(within(arts).getByRole("radio", { name: "Coruja" }));
  expect(onChange).toHaveBeenLastCalledWith({ kind: "art", id: "owl" });
  await waitFor(() => expect(within(arts).getByRole("radio", { name: "Coruja" }).getAttribute("aria-checked")).toBe("true"));

  fireEvent.click(screen.getByRole("tab", { name: "Ícone" }));
  fireEvent.click(await screen.findByRole("radio", { name: "Foguete" }));
  expect(onChange).toHaveBeenLastCalledWith({ kind: "icon", icon: "rocket", color: "blue" });
  fireEvent.click(within(screen.getByRole("radiogroup", { name: "Cor" })).getByRole("radio", { name: "Verde" }));
  expect(onChange).toHaveBeenLastCalledWith({ kind: "icon", icon: "rocket", color: "green" });

  await act(async () => {
    const result = await createAgent().act({ steps: [{ action: "press", ref: "Usar o padrão" }] });
    expect(result.ok, result.error?.message).toBe(true);
  });
  expect(onChange).toHaveBeenLastCalledWith(null);
});

test("enviar uma imagem guarda no daemon e escolhe o id devolvido", async () => {
  const upload = vi.spyOn(api, "uploadAvatar").mockResolvedValue({ id: "11111111-2222-4333-8444-555555555555" });
  vi.spyOn(api, "avatarBlob").mockResolvedValue(new Blob(["png"], { type: "image/png" }));
  const onChange = vi.fn();
  const { container } = wrap(<Harness onChange={onChange} />);
  fireEvent.click(screen.getByRole("tab", { name: "Imagem" }));
  const input = container.querySelector('input[type="file"]') as HTMLInputElement;
  const file = new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], "rosto.png", { type: "image/png" });
  fireEvent.change(input, { target: { files: [file] } });
  await waitFor(() => expect(upload).toHaveBeenCalledWith(file));
  await waitFor(() => expect(onChange).toHaveBeenLastCalledWith({ kind: "image", id: "11111111-2222-4333-8444-555555555555" }));
});

test("arquivo que não é imagem aceita fica de fora com o motivo", async () => {
  const upload = vi.spyOn(api, "uploadAvatar");
  const { container } = wrap(<Harness onChange={vi.fn()} />);
  fireEvent.click(screen.getByRole("tab", { name: "Imagem" }));
  const input = container.querySelector('input[type="file"]') as HTMLInputElement;
  fireEvent.change(input, { target: { files: [new File(["<svg/>"], "x.svg", { type: "image/svg+xml" })] } });
  expect(await screen.findByRole("alert")).toHaveProperty("textContent", "Use uma imagem PNG, JPEG ou WebP.");
  expect(upload).not.toHaveBeenCalled();
});

test("o botão de avatar abre o seletor num popover", async () => {
  const onChange = vi.fn();
  wrap(<AvatarButton value={null} onChange={onChange} name="Revisor" />);
  fireEvent.click(screen.getByRole("button", { name: "Trocar o avatar" }));
  const popover = await screen.findByRole("dialog", { name: "Avatar" });
  fireEvent.click(within(popover).getByRole("radio", { name: "Baleia" }));
  expect(onChange).toHaveBeenLastCalledWith({ kind: "art", id: "whale" });
});
