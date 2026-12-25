// O editor do layout da conversa (ADR 0066): um desenho da tela com as peças em cada lugar. Arrastar, o teclado e o
// olho gravam na hora, e a conversa aberta atrás já muda.
import { useMemo, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { EyeIcon, EyeOffIcon, GripVerticalIcon, LockIcon, PuzzleIcon, RotateCcwIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { runAction, useActionHandler } from "@/lib/actions";
import {
  CHAT_PRESETS, CHAT_SLOTS, accepts, isPluginPiece, isRequired, rearrange, sameLayout, togglePiece, withPlugins,
  type ChatLayout, type ChatPiece, type ChatSlot,
} from "@/lib/chat-layout";
import { cx } from "@/lib/cx";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { MenuItem } from "@ui-sdk/react/menu";
import { BlocksItem, BlocksList, BlocksRoot } from "./board/blocks-parts";
import { useContributions } from "./PluginSurfaces";

const OPEN = "view.customizeChat";

/** A entrada nos menus da conversa. */
export function CustomizeChatItem() {
  const { t } = useTranslation();
  return <>
    <MenuItem onSelect={() => void runAction(OPEN, undefined, "menu")}>{t("chatLayout.menu")}</MenuItem>
    <MenuItem onSelect={() => void runAction("view.restyle", undefined, "menu")}>{t("customStyle.menu")}</MenuItem>
  </>;
}

/** Quem trata a ação da paleta e dos menus, montado uma vez no shell. */
export function ChatLayoutHost() {
  const [open, setOpen] = useState(false);
  const layout = useUserSettings().chatLayout;
  const update = useUpdateUserSettings();
  useActionHandler(OPEN, () => setOpen(true));
  return <ChatLayoutDialog open={open} onClose={() => setOpen(false)} layout={layout} onChange={(chatLayout) => update({ chatLayout })} />;
}

export function ChatLayoutDialog({ open, onClose, layout, onChange }: {
  open: boolean;
  onClose: () => void;
  layout: ChatLayout;
  onChange: (next: ChatLayout) => void;
}) {
  const { t } = useTranslation();
  return (
    <Dialog open={open} onOpenChange={(next) => { if (!next) onClose(); }}>
      <DialogBackdrop />
      <DialogContent className="modal-lg">
        <DialogTitle className="text-lg font-semibold">{t("chatLayout.title")}</DialogTitle>
        <DialogDescription className="text-muted-fg text-sm">{t("chatLayout.hint")}</DialogDescription>
        {open && <Editor layout={layout} onChange={onChange} />}
        <div className="flex justify-end"><DialogClose>{t("chatLayout.done")}</DialogClose></div>
      </DialogContent>
    </Dialog>
  );
}

function Editor({ layout: saved, onChange }: { layout: ChatLayout; onChange: (next: ChatLayout) => void }) {
  const { t } = useTranslation();
  const plugins = useContributions("chat");
  const layout = useMemo(() => withPlugins(saved, plugins), [saved, plugins]);
  const byKey = useMemo(() => new Map<string, (typeof plugins)[number]>(plugins.map((item) => [item.key, item])), [plugins]);
  // A peça de um plugin desligado não aparece aqui, mas o `rearrange` guarda o lugar dela.
  const lists = useMemo(() => Object.fromEntries(CHAT_SLOTS.map((slot) => [
    slot, layout.slots[slot].filter((id) => !isPluginPiece(id) || byKey.has(id)),
  ])), [layout, byKey]);
  const nameOf = (id: string) => byKey.get(id)?.label ?? t(`chatLayout.piece.${id}`);
  const slotName = (slot: string) => t(`chatLayout.slot.${slot}`);

  return (
    <>
      <div className="flex flex-wrap items-center gap-2">
        <div role="group" aria-label={t("chatLayout.presets")} className="flex flex-wrap gap-1">
          {Object.entries(CHAT_PRESETS).map(([id, preset]) => (
            <Button key={id} aria-pressed={sameLayout(layout, withPlugins(preset, plugins))} onClick={() => onChange(preset)}
              className="aria-pressed:border-primary aria-pressed:bg-primary/10 h-8 px-2 text-xs">
              {t(`chatLayout.preset.${id}`)}
            </Button>
          ))}
        </div>
        <Button className="text-muted-fg ms-auto h-8 border-transparent bg-transparent px-2 text-xs shadow-none" onClick={() => onChange(CHAT_PRESETS.standard)}>
          <RotateCcwIcon aria-hidden className="size-3.5" /> {t("chatLayout.reset")}
        </Button>
      </div>
      <BlocksRoot
        aria-label={t("chatLayout.editor")}
        lists={lists}
        order={() => [...CHAT_SLOTS]}
        accepts={accepts}
        onChange={(next) => onChange(rearrange(layout, next))}
        itemLabel={nameOf}
        listLabel={slotName}
        message={(m) => t(`board.message.${m.type}`, { label: m.label, list: m.list })}
        className="border-line flex flex-col rounded-xl border"
      >
        {(state) => {
          const area = (slot: ChatSlot, className?: string) => (
            <Area slot={slot} name={slotName(slot)} className={className}>
              {(state.lists[slot] ?? []).map((id) => (
                <Piece key={id} id={id as ChatPiece} name={nameOf(id)} plugin={byKey.get(id)?.plugin}
                  hidden={layout.hidden.includes(id as ChatPiece)} onToggle={() => onChange(togglePiece(layout, id as ChatPiece))} />
              ))}
            </Area>
          );
          return <>
            <div className="border-line grid items-start gap-2 border-b p-2 sm:grid-cols-3">
              <p className="text-muted-fg px-1 text-xs sm:col-span-3">{t("chatLayout.titlePlace")}</p>
              {area("status")}{area("actions")}{area("view")}
            </div>
            <p className="text-muted-fg py-4 text-center text-xs">{t("chatLayout.transcript")}</p>
            <div className="flex flex-col gap-2 p-2 pt-0">
              {area("above")}
              <div className="border-line rounded-lg border p-2">
                <p className="text-muted-fg px-1 pb-2 text-xs">{t("chatLayout.field")}</p>
                <div className="grid items-start gap-2 sm:grid-cols-2">{area("tools")}{area("send")}</div>
              </div>
              {area("line")}
            </div>
          </>;
        }}
      </BlocksRoot>
    </>
  );
}

function Area({ slot, name, className, children }: { slot: ChatSlot; name: string; className?: string; children: ReactNode }) {
  const { t } = useTranslation();
  return (
    <section aria-label={name} className={cx("bg-muted/40 flex min-w-0 flex-col gap-1 rounded-lg p-1.5", className)}>
      <h3 className="text-muted-fg px-1 text-xs font-medium">{name}</h3>
      <BlocksList
        value={slot}
        aria-label={name}
        data-empty-label={t("chatLayout.empty")}
        className={cx(
          "flex min-h-9 flex-col gap-1 rounded-md transition-opacity data-refuses:opacity-40",
          "data-over:bg-primary/10 data-over:outline-primary data-over:outline-2 data-over:outline-dashed",
          "empty:before:text-muted-fg empty:before:p-2 empty:before:text-xs empty:before:content-[attr(data-empty-label)]",
        )}
      >
        {children}
      </BlocksList>
    </section>
  );
}

function Piece({ id, name, plugin, hidden, onToggle }: { id: ChatPiece; name: string; plugin?: string; hidden: boolean; onToggle: () => void }) {
  const { t } = useTranslation();
  return (
    <BlocksItem
      value={id}
      tabIndex={0}
      className={cx(
        "border-line bg-bg flex h-8 cursor-grab touch-none items-center gap-1.5 rounded-md border px-1.5 text-sm select-none",
        "focus-visible:outline-primary focus-visible:outline-2 data-moving:border-dashed data-moving:opacity-40",
      )}
    >
      <GripVerticalIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
      {plugin && <span title={t("chatLayout.plugin", { plugin })}><PuzzleIcon aria-hidden className="text-primary size-3.5" /></span>}
      <span className={cx("min-w-0 flex-1 truncate", hidden && "text-muted-fg line-through")} title={name}>{name}</span>
      {isRequired(id) ? (
        <span role="img" aria-label={t("chatLayout.required")} title={t("chatLayout.required")} className="text-muted-fg flex size-7 shrink-0 items-center justify-center">
          <LockIcon aria-hidden className="size-3.5" />
        </span>
      ) : (
        <Button
          aria-pressed={!hidden}
          aria-label={t("chatLayout.visible", { piece: name })}
          title={t(hidden ? "chatLayout.hidden" : "chatLayout.shown")}
          onClick={onToggle}
          className="text-muted-fg size-7 shrink-0 border-transparent bg-transparent p-0 shadow-none"
        >
          {hidden ? <EyeOffIcon aria-hidden className="size-4" /> : <EyeIcon aria-hidden className="size-4" />}
        </Button>
      )}
    </BlocksItem>
  );
}
