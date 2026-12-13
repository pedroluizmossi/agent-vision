/**
 * Escolha do avatar de um preset ou bot: uma arte do app, um ícone com cor ou uma imagem enviada (guardada pelo
 * daemon em `POST /api/avatars`). Nada é salvo aqui: quem usa guarda o `Avatar` no próprio formulário.
 *
 *   <AvatarPicker value={draft.avatar ?? null} onChange={(avatar) => set("avatar", avatar)} name={draft.name} />
 *   <AvatarButton value={...} onChange={...} name={...} />   // o avatar como botão que abre o seletor num popover
 *
 * - `value`: o avatar escolhido, ou `null` para a arte padrão do `name` (`defaultAvatar`).
 * - `onChange(avatar | null)`: a cada escolha; "Usar o padrão" manda `null`.
 * - `name`: o nome do preset ou bot, para a prévia da arte padrão.
 * - `preview` (só `AvatarPicker`, padrão `true`): mostra a prévia grande ao lado das abas.
 */
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ImageUpIcon, RotateCcwIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { FileInput, FileInputDropzone, FileInputTrigger, type FileRejection } from "@ui-sdk/react/file-input";
import { Popover, PopoverContent, PopoverDescription, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Radio, RadioGroup } from "@ui-sdk/react/radio";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import { api, type Avatar } from "@/api";
import {
  AGENT_LOGOS,
  AVATAR_ART,
  AVATAR_COLOR_NAMES,
  AVATAR_ICONS,
  AVATAR_ICON_NAMES,
  AVATAR_UPLOAD_MAX_BYTES,
  AVATAR_UPLOAD_TYPES,
} from "@/lib/avatars";
import { cx } from "@/lib/cx";
import { EntityAvatar } from "./EntityAvatar";
import { defineControl } from "@/lib/control-actions";

const useDefaultAction = defineControl("avatarPicker.useDefault", "avatar.useDefault");


type Kind = Avatar["kind"];

export interface AvatarPickerProps {
  value: Avatar | null;
  onChange: (avatar: Avatar | null) => void;
  name: string;
}

const TILE =
  "relative flex cursor-pointer items-center justify-center rounded-md border border-transparent p-0.5 hover:border-line has-[[data-checked]]:border-primary has-[[data-checked]]:ring-1 has-[[data-checked]]:ring-primary has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-primary";

export function AvatarPicker({ value, onChange, name, preview = true }: AvatarPickerProps & { preview?: boolean }) {
  const { t } = useTranslation();
  const [tab, setTab] = useState<Kind>(value?.kind ?? "art");
  const [color, setColor] = useState(value?.kind === "icon" ? value.color : "blue");
  const icon = value?.kind === "icon" ? value.icon : null;

  return (
    <div className="flex flex-col gap-3 sm:flex-row sm:items-start">
      {preview && (
        <div className="flex shrink-0 flex-col items-center gap-2">
          <EntityAvatar avatar={value} name={name} size="xl" />
          {value && (
            <Button className="text-xs" {...useDefaultAction.button(() => onChange(null))}>
              <RotateCcwIcon aria-hidden /> <span>{t("avatar.useDefault")}</span>
            </Button>
          )}
        </div>
      )}
      <Tabs value={tab} onValueChange={(v) => v && setTab(v as Kind)} className="flex min-w-0 flex-1 flex-col gap-2">
        <TabsList aria-label={t("avatar.kind")}>
          <TabsTab value="art">{t("avatar.tab.art")}</TabsTab>
          <TabsTab value="icon">{t("avatar.tab.icon")}</TabsTab>
          <TabsTab value="image">{t("avatar.tab.image")}</TabsTab>
        </TabsList>

        <TabsPanel value="art">
          <RadioGroup
            aria-label={t("avatar.arts")}
            value={value?.kind === "art" ? value.id : null}
            onValueChange={(id) => typeof id === "string" && onChange({ kind: "art", id })}
            className="grid grid-cols-[repeat(auto-fill,minmax(2.75rem,1fr))] gap-1"
          >
            {[...AGENT_LOGOS, ...AVATAR_ART].map((art) => (
              <label key={art.id} className={TILE} title={t(`avatar.art.${art.id}`)}>
                <Radio value={art.id} aria-label={t(`avatar.art.${art.id}`)} className="sr-only" />
                <EntityAvatar avatar={{ kind: "art", id: art.id }} name={art.id} size="md" className="size-10" />
              </label>
            ))}
          </RadioGroup>
          {!value && <p className="text-muted-fg mt-2 text-xs">{t("avatar.defaultHint")}</p>}
        </TabsPanel>

        <TabsPanel value="icon" className="flex flex-col gap-3">
          <RadioGroup
            aria-label={t("avatar.icons")}
            value={icon}
            onValueChange={(next) => typeof next === "string" && onChange({ kind: "icon", icon: next, color })}
            className="grid grid-cols-[repeat(auto-fill,minmax(2.25rem,1fr))] gap-1"
          >
            {AVATAR_ICON_NAMES.map((id) => {
              const Icon = AVATAR_ICONS[id]!;
              return (
                <label key={id} className={cx(TILE, "text-muted-fg hover:text-fg h-9")} title={t(`avatar.icon.${id}`)}>
                  <Radio value={id} aria-label={t(`avatar.icon.${id}`)} className="sr-only" />
                  <Icon aria-hidden className="size-4" />
                </label>
              );
            })}
          </RadioGroup>
          <RadioGroup
            aria-label={t("avatar.color")}
            value={color}
            onValueChange={(next) => {
              if (typeof next !== "string") return;
              setColor(next);
              onChange({ kind: "icon", icon: icon ?? "bot", color: next });
            }}
            className="flex flex-wrap gap-1"
          >
            {AVATAR_COLOR_NAMES.map((id) => (
              <label key={id} className={TILE} title={t(`avatar.color.${id}`)}>
                <Radio value={id} aria-label={t(`avatar.color.${id}`)} className="sr-only" />
                <EntityAvatar avatar={{ kind: "icon", icon: icon ?? "bot", color: id }} name={id} size="sm" />
              </label>
            ))}
          </RadioGroup>
        </TabsPanel>

        <TabsPanel value="image">
          <AvatarUpload current={value?.kind === "image" ? value : null} onUploaded={(id) => onChange({ kind: "image", id })} />
        </TabsPanel>
      </Tabs>
    </div>
  );
}

function AvatarUpload({ current, onUploaded }: { current: Avatar | null; onUploaded: (id: string) => void }) {
  const { t } = useTranslation();
  const [sending, setSending] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const send = async (file: File | undefined) => {
    if (!file) return;
    setProblem(null);
    setSending(true);
    try {
      const { id } = await api.uploadAvatar(file);
      onUploaded(id);
    } catch (e) {
      setProblem(e instanceof Error && e.message ? e.message : t("avatar.uploadError"));
    } finally {
      setSending(false);
    }
  };
  const reject = (rejected: FileRejection[]) => {
    const reasons = rejected.flatMap((r) => r.reasons);
    setProblem(t(reasons.includes("file-too-large") ? "avatar.tooLarge" : "avatar.wrongType"));
  };

  return (
    <FileInput
      accept={AVATAR_UPLOAD_TYPES}
      maxSize={AVATAR_UPLOAD_MAX_BYTES}
      value={[]}
      onValueChange={(files) => void send(files[0])}
      onReject={reject}
      disabled={sending}
    >
      <FileInputDropzone className="border-line flex flex-col items-center gap-2 rounded-lg border border-dashed p-4 text-center data-dragging:border-primary">
        <ImageUpIcon aria-hidden className="text-muted-fg size-5" />
        <FileInputTrigger>{t(current ? "avatar.replace" : "avatar.upload")}</FileInputTrigger>
        <p className="text-muted-fg text-xs">{t("avatar.uploadHint")}</p>
        {sending && <p role="status" className="av-shimmer text-muted-fg text-xs">{t("avatar.uploading")}</p>}
        {problem && <p role="alert" className="text-failed text-xs">{problem}</p>}
      </FileInputDropzone>
    </FileInput>
  );
}

/** O avatar como botão: abre o seletor num popover. Para formulários onde o seletor inteiro não cabe. */
export function AvatarButton({ value, onChange, name, size = "lg" }: AvatarPickerProps & { size?: "md" | "lg" }) {
  const { t } = useTranslation();
  return (
    <Popover>
      <PopoverTrigger
        aria-label={t("avatar.change")}
        title={t("avatar.change")}
        className="h-auto shrink-0 rounded-lg border-0 bg-transparent p-0 shadow-none"
      >
        <EntityAvatar avatar={value} name={name} size={size} />
      </PopoverTrigger>
      <PopoverContent className="w-[26rem] max-w-[calc(100vw-2rem)]">
        <PopoverTitle>{t("avatar.title")}</PopoverTitle>
        <PopoverDescription>{t("avatar.description")}</PopoverDescription>
        <AvatarPicker value={value} onChange={onChange} name={name} />
      </PopoverContent>
    </Popover>
  );
}
