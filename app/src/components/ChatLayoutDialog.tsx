// O editor do layout da conversa (ADR 0066): um desenho da tela com as peças em cada lugar. Arrastar, o teclado e o
// olho gravam na hora, e a conversa aberta atrás já muda.
import { useMemo, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { EyeIcon, EyeOffIcon, GripVerticalIcon, LayoutTemplateIcon, LockIcon, PaintbrushIcon, PuzzleIcon, RotateCcwIcon, SaveIcon, SlidersHorizontalIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { runAction, useActionHandler } from "@/lib/actions";
import {
  CHAT_PRESETS, CHAT_SLOTS, MAX_LAYOUT_NAME, MAX_SAVED_LAYOUTS, accepts, isPluginPiece, isRequired, rearrange, sameLayout,
  saveLayout, savedNamed, togglePiece, withPlugins,
  type ChatLayout, type ChatPiece, type ChatSlot,
} from "@/lib/chat-layout";
import { cx } from "@/lib/cx";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { Input } from "@ui-sdk/react/input";
import { MenuItem, MenuItemIndicator, MenuRadioGroup, MenuRadioItem, MenuSub, MenuSubContent, MenuSubTrigger } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import { count } from "@/lib/format";
import type { UserSettings } from "@/lib/user-settings";
import { BlocksItem, BlocksList, BlocksRoot } from "./board/blocks-parts";
import { useContributions } from "./PluginSurfaces";

const OPEN = "view.customizeChat";

/** A entrada nos menus da conversa. */
export function CustomizeChatItem() {
  const { t } = useTranslation();
  return <>
    <ChatLayoutSubmenu />
    <MenuItem onSelect={() => void runAction(OPEN, undefined, "menu")}><SlidersHorizontalIcon aria-hidden className="size-3.5" />{t("chatLayout.menu")}</MenuItem>
    <MenuItem onSelect={() => void runAction("view.restyle", undefined, "menu")}><PaintbrushIcon aria-hidden className="size-3.5" />{t("customStyle.menu")}</MenuItem>
  </>;
}

/** Quem trata a ação da paleta e dos menus, montado uma vez no shell. */
export function ChatLayoutHost() {
  const [open, setOpen] = useState(false);
  const settings = useUserSettings();
  const update = useUpdateUserSettings();
  useActionHandler(OPEN, () => setOpen(true));
  return <ChatLayoutDialog open={open} onClose={() => setOpen(false)} settings={settings} update={update} />;
}

type LayoutSettings = {
  settings: Pick<UserSettings, "chatLayout" | "savedChatLayouts">;
  update: (patch: Partial<UserSettings>) => void;
};

/** Os layouts prontos e os guardados, qual está em uso e como trocar. */
function useLayoutChoices({ settings, update }: LayoutSettings) {
  const { t } = useTranslation();
  const plugins = useContributions("chat");
  const layout = useMemo(() => withPlugins(settings.chatLayout, plugins), [settings.chatLayout, plugins]);
  const choices = [
    ...Object.entries(CHAT_PRESETS).map(([id, preset]) => ({ key: `preset:${id}`, name: t(`chatLayout.preset.${id}`), layout: preset, own: false })),
    ...settings.savedChatLayouts.map((saved) => ({ key: `own:${saved.name}`, name: saved.name, layout: saved.layout, own: true })),
  ];
  // O guardado vem antes: pode ser igual a um pronto, e foi o usuário que deu o nome.
  const active = choices.findLast((choice) => sameLayout(layout, withPlugins(choice.layout, plugins)))?.key;
  const undoable = (message: string, before: Partial<UserSettings>) =>
    toast(message, { action: { label: t("chatLayout.undo"), onAction: () => update(before) } });
  const apply = (next: ChatLayout) => {
    // Uma arrumação sem nome não volta por escolha nenhuma da lista.
    if (!active) undoable(t("chatLayout.replaced"), { chatLayout: settings.chatLayout });
    update({ chatLayout: next });
  };
  const remove = (name: string) => {
    undoable(t("chatLayout.removed", { name }), { savedChatLayouts: settings.savedChatLayouts });
    update({ savedChatLayouts: settings.savedChatLayouts.filter((saved) => saved.name !== name) });
  };
  return { layout, plugins, choices, active, apply, remove };
}

/** A troca rápida, no menu da conversa. */
function ChatLayoutSubmenu() {
  const { t } = useTranslation();
  const { choices, active, apply } = useLayoutChoices({ settings: useUserSettings(), update: useUpdateUserSettings() });
  return (
    <MenuSub>
      <MenuSubTrigger><LayoutTemplateIcon aria-hidden className="size-3.5" /> {t("chatLayout.switch")}</MenuSubTrigger>
      <MenuSubContent className="min-w-48">
        <MenuRadioGroup value={active ?? ""} onValueChange={(key) => {
          const choice = choices.find((other) => other.key === key);
          if (choice) apply(choice.layout);
        }}>
          {choices.map((choice) => (
            <MenuRadioItem key={choice.key} value={choice.key} closeOnSelect>
              <MenuItemIndicator />
              <span className="max-w-64 truncate">{choice.name}</span>
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      </MenuSubContent>
    </MenuSub>
  );
}

export function ChatLayoutDialog({ open, onClose, settings, update }: LayoutSettings & { open: boolean; onClose: () => void }) {
  const { t } = useTranslation();
  return (
    <Dialog open={open} onOpenChange={(next) => { if (!next) onClose(); }}>
      <DialogBackdrop />
      <DialogContent className="modal-lg">
        <DialogTitle className="text-lg font-semibold">{t("chatLayout.title")}</DialogTitle>
        <DialogDescription className="text-muted-fg text-sm">{t("chatLayout.hint")}</DialogDescription>
        {open && <Editor settings={settings} update={update} />}
        <div className="flex justify-end"><DialogClose>{t("chatLayout.done")}</DialogClose></div>
      </DialogContent>
    </Dialog>
  );
}

/** Guardar a arrumação atual com um nome; o nome que já existe é substituído, e o botão diz isso. */
function SaveLayout({ settings, update, layout }: LayoutSettings & { layout: ChatLayout }) {
  const { t } = useTranslation();
  const [name, setName] = useState("");
  const list = settings.savedChatLayouts;
  const exists = savedNamed(list, name);
  const full = !exists && list.length >= MAX_SAVED_LAYOUTS;
  return (
    <form className="flex flex-wrap items-center gap-2" onSubmit={(e) => {
      e.preventDefault();
      // O diálogo pode estar dentro das Configurações, que têm os próprios formulários.
      e.stopPropagation();
      const next = saveLayout(list, name, layout);
      if (!next) return;
      update({ savedChatLayouts: next });
      setName("");
    }}>
      <Input aria-label={t("chatLayout.name")} placeholder={t("chatLayout.namePlaceholder")} value={name} maxLength={MAX_LAYOUT_NAME}
        onValueChange={setName} className="h-8 w-56 text-sm" />
      <Button type="submit" disabled={!name.trim() || full} className="h-8 px-2 text-xs">
        <SaveIcon aria-hidden className="size-3.5" /> {exists ? t("chatLayout.replace", { name: exists.name }) : t("chatLayout.save")}
      </Button>
      {full && <span role="status" className="text-muted-fg text-xs">{t("chatLayout.full", { max: count(MAX_SAVED_LAYOUTS) })}</span>}
    </form>
  );
}

function Editor({ settings, update }: LayoutSettings) {
  const { t } = useTranslation();
  const { layout, plugins, choices, active, apply, remove } = useLayoutChoices({ settings, update });
  const onChange = (chatLayout: ChatLayout) => update({ chatLayout });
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
          {choices.map((choice) => (
            <span key={choice.key} className="flex">
              <Button aria-pressed={choice.key === active} onClick={() => apply(choice.layout)}
                className={cx("aria-pressed:border-primary aria-pressed:bg-primary/10 h-8 max-w-56 px-2 text-xs", choice.own && "rounded-e-none")}>
                <span className="truncate">{choice.name}</span>
              </Button>
              {choice.own && (
                <Button aria-label={t("chatLayout.remove", { name: choice.name })} title={t("chatLayout.remove", { name: choice.name })}
                  onClick={() => remove(choice.name)} className="text-muted-fg h-8 w-7 rounded-s-none border-s-0 p-0">
                  <XIcon aria-hidden className="size-3.5" />
                </Button>
              )}
            </span>
          ))}
        </div>
        <Button className="text-muted-fg ms-auto h-8 border-transparent bg-transparent px-2 text-xs shadow-none" onClick={() => apply(CHAT_PRESETS.standard)}>
          <RotateCcwIcon aria-hidden className="size-3.5" /> {t("chatLayout.reset")}
        </Button>
      </div>
      <SaveLayout settings={settings} update={update} layout={layout} />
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
