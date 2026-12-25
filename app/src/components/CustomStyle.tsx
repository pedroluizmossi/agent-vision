// O estilo próprio em vigor (ADR 0067): o CSS na página, a barra da prévia (Manter e Desfazer) e o modo de apontar o que
// mudar. Montado uma vez no shell.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { PaintbrushIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import type { AppearanceDraft } from "@/api";
import { useActionHandler } from "@/lib/actions";
import { askForStyle, currentLook, targetOf, useAppearance, useChangeAppearance, useOriginalLookNeeded, type StyleTarget } from "@/lib/custom-style";
import { useSubmitTask } from "@/lib/daemon";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";

const STYLE_ID = "av-custom-style";

export function CustomStyleHost() {
  const { t } = useTranslation();
  const on = useUserSettings().customStyle;
  const update = useUpdateUserSettings();
  const { data } = useAppearance();
  const guarded = useOriginalLookNeeded();
  const draft = data?.draft ?? null;
  // A prévia aparece mesmo com o estilo desligado: foi o usuário que acabou de pedir.
  const css = guarded ? "" : draft ? draft.css : on ? data?.css ?? "" : "";

  useLayoutEffect(() => {
    if (!css) return;
    const style = document.createElement("style");
    style.id = STYLE_ID;
    style.textContent = css;
    // No fim do `head`, fora das camadas: vence as regras do app.
    document.head.append(style);
    return () => style.remove();
  }, [css]);

  // O atalho que sempre funciona, para um estilo que escondeu o que não devia.
  useActionHandler("view.toggleCustomStyle", () => {
    update({ customStyle: !on });
    toast(t(on ? "customStyle.off" : "customStyle.on"));
  });
  return <>
    {draft && <PreviewBar key={draft.id} draft={draft} paused={guarded} />}
    <Restyle />
  </>;
}

/** O centro do elemento está à vista e recebe o clique? */
function reachable(element: Element) {
  const { x, y, width, height } = element.getBoundingClientRect();
  const hit = document.elementFromPoint(x + width / 2, y + height / 2);
  return !!hit && element.contains(hit) && (element.checkVisibility?.({ opacityProperty: true, visibilityProperty: true }) ?? true);
}

function PreviewBar({ draft, paused }: { draft: AppearanceDraft; paused: boolean }) {
  const { t } = useTranslation();
  const change = useChangeAppearance();
  const undo = useRef<HTMLButtonElement>(null);
  const answer = (keep: boolean) => change.mutate({ draft: draft.id, keep }, {
    onError: (e) => toast.error(t("customStyle.error"), { description: e.message }),
  });
  const discard = useRef(answer);
  discard.current = answer;

  // Um CSS que tira o Desfazer do alcance prenderia o usuário nele: some sozinho. Compara com e sem o estilo, porque um
  // diálogo aberto também cobre a barra, e isso não é culpa dele.
  useEffect(() => {
    if (paused || !document.elementFromPoint) return;
    const timer = setTimeout(() => {
      const style = document.getElementById(STYLE_ID) as HTMLStyleElement | null;
      if (!undo.current || !style?.sheet || reachable(undo.current)) return;
      style.sheet.disabled = true;
      const before = reachable(undo.current);
      style.sheet.disabled = false;
      if (!before) return;
      discard.current(false);
      toast.error(t("customStyle.blocked"), { description: t("customStyle.blockedHint") });
    }, 400);
    return () => clearTimeout(timer);
  }, [paused, t]);

  return createPortal(
    <section aria-label={t("customStyle.preview")} role="status"
      className="border-line bg-bg text-fg fixed top-2 left-1/2 z-[2147483000] flex w-max max-w-[min(40rem,calc(100vw-2rem))] -translate-x-1/2 items-center gap-3 rounded-lg border px-3 py-2 text-sm shadow-lg">
      <PaintbrushIcon aria-hidden className="text-primary size-4 shrink-0" />
      <span className="min-w-0 flex-1">
        <span className="line-clamp-2">{draft.summary}</span>
        {paused && <span className="text-muted-fg block text-xs">{t("customStyle.paused")}</span>}
      </span>
      <Button ref={undo} disabled={change.isPending} onClick={() => answer(false)}>{t("customStyle.undo")}</Button>
      <Button disabled={change.isPending} onClick={() => answer(true)} className="bg-primary text-primary-fg border-primary">{t("customStyle.keep")}</Button>
    </section>,
    document.body,
  );
}

/** Apontar o que mudar e escrever o pedido. */
function Restyle() {
  const [picking, setPicking] = useState(false);
  const [target, setTarget] = useState<StyleTarget | "app" | null>(null);
  useActionHandler("view.restyle", () => setPicking(true));
  return <>
    {picking && <Picker onCancel={() => setPicking(false)} onPick={(next) => { setPicking(false); setTarget(next); }} />}
    {target && <RequestDialog target={target} onClose={() => setTarget(null)} />}
  </>;
}

function Picker({ onPick, onCancel }: { onPick: (target: StyleTarget | "app") => void; onCancel: () => void }) {
  const { t } = useTranslation();
  const [over, setOver] = useState<StyleTarget | null>(null);
  const bar = useRef<HTMLElement>(null);
  const latest = useRef({ onPick, onCancel });
  latest.current = { onPick, onCancel };
  // Na captura e só enquanto se aponta: o clique escolhe o botão em vez de apertá-lo.
  useEffect(() => {
    const own = (event: Event) => bar.current?.contains(event.target as Node);
    const at = (event: Event) => targetOf(event.target instanceof Element ? event.target : null);
    const move = (event: Event) => setOver(own(event) ? null : at(event));
    const hold = (event: Event) => {
      if (own(event)) return;
      event.preventDefault();
      event.stopPropagation();
    };
    const click = (event: Event) => {
      if (own(event)) return;
      hold(event);
      const found = at(event);
      if (found) latest.current.onPick(found);
    };
    const options = { capture: true };
    document.addEventListener("pointermove", move, options);
    document.addEventListener("pointerdown", hold, options);
    document.addEventListener("mousedown", hold, options);
    document.addEventListener("click", click, options);
    return () => {
      document.removeEventListener("pointermove", move, options);
      document.removeEventListener("pointerdown", hold, options);
      document.removeEventListener("mousedown", hold, options);
      document.removeEventListener("click", click, options);
    };
  }, []);
  // O foco vem para a barra: Esc cancela aqui, sem chegar ao campo da conversa, onde pararia o agent.
  const cancel = useRef<HTMLButtonElement>(null);
  useEffect(() => cancel.current?.focus(), []);
  const box = over?.element.getBoundingClientRect();
  return createPortal(<>
    {box && <div aria-hidden className="border-primary bg-primary/10 pointer-events-none fixed z-[2147483000] rounded-md border-2"
      style={{ left: box.x - 3, top: box.y - 3, width: box.width + 6, height: box.height + 6 }} />}
    <section ref={bar} role="status" onKeyDown={(e) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      onCancel();
    }} className="border-line bg-bg text-fg fixed top-2 left-1/2 z-[2147483001] flex -translate-x-1/2 items-center gap-3 rounded-lg border px-3 py-2 text-sm shadow-lg">
      <PaintbrushIcon aria-hidden className="text-primary size-4" />
      <span>{over ? nameOf(over, t) : t("customStyle.pick")}</span>
      <Button onClick={() => onPick("app")}>{t("customStyle.wholeApp")}</Button>
      <Button ref={cancel} onClick={onCancel}>{t("customStyle.cancel")}</Button>
    </section>
  </>, document.body);
}

const nameOf = (target: StyleTarget, t: TFunction) =>
  target.area ? t(`customStyle.area.${target.area}`)
    : target.piece ? t(`chatLayout.piece.${target.piece}`, { defaultValue: target.label || target.piece })
      : target.label || target.selector;

function RequestDialog({ target, onClose }: { target: StyleTarget | "app"; onClose: () => void }) {
  const { t } = useTranslation();
  const agent = useUserSettings().agent;
  const submit = useSubmitTask();
  const navigate = useNavigate();
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const name = target === "app" ? t("customStyle.wholeApp") : nameOf(target, t);
  const send = async () => {
    if (!text.trim() || sending) return;
    setSending(true);
    try {
      const where = target === "app" ? t("customStyle.promptApp") : t("customStyle.promptTarget", { name, selector: target.selector, look: currentLook(target) });
      const task = await askForStyle(`${text.trim()}\n\n${where}`, agent, submit.mutateAsync);
      toast.success(t("customStyle.sent"), {
        action: { label: t("customStyle.follow"), onAction: () => void navigate({ to: "/chat/$taskId", params: { taskId: task.id } }) },
      });
      onClose();
    } catch (e) {
      setError((e as Error).message);
      setSending(false);
    }
  };
  return (
    <Dialog open onOpenChange={(next) => { if (!next) onClose(); }}>
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        <DialogTitle className="text-lg font-semibold">{t("customStyle.askTitle", { name })}</DialogTitle>
        <Field>
          <FieldLabel>{t("customStyle.ask")}</FieldLabel>
          <Textarea autoFocus rows={3} value={text} onValueChange={setText} submitShortcut="enter" onSubmit={() => void send()} placeholder={t("customStyle.placeholder")} />
          <FieldDescription>{t("customStyle.askHint")}</FieldDescription>
        </Field>
        {error && <p role="alert" className="text-failed text-sm">{error}</p>}
        <div className="flex justify-end gap-2">
          <DialogClose>{t("customStyle.cancel")}</DialogClose>
          <Button disabled={!text.trim() || sending} onClick={() => void send()} className="bg-primary text-primary-fg border-primary">{t("customStyle.send")}</Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
