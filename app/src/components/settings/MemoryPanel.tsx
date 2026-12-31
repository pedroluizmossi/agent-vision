import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "@tanstack/react-router";
import { PencilIcon, SearchIcon, TrashIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { DialogClose } from "@ui-sdk/react/dialog";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { toast } from "@ui-sdk/react/toast";
import { api, type Preference, type PreferenceSuggestion, type RuleOwner } from "@/api";
import { RuleForm } from "@/components/rules/RuleForm";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { ASSISTANT_CONVERSATION, ASSISTANT_ROLE } from "@/lib/assistant";
import { conversationRoute } from "@/lib/chats";
import { cx } from "@/lib/cx";
import {
  useAcceptRule,
  useAgentPreferences,
  useBots,
  useDismissRule,
  useMemorySettings,
  useProjects,
  useRemoveAgentPreference,
  useRuleSuggestions,
  useSaveAgentPreference,
  useSaveMemorySettings,
  useSubmitTask,
  useTask,
} from "@/lib/daemon";
import { count, dayMonth } from "@/lib/format";
import { ownerKey } from "@/lib/rules";
import { useScreenProject } from "@/lib/screen-project";
import { useUserSettings } from "@/lib/settings-context";

/** O daemon recusa listas mais longas, por dono (`av_core::preferences`). */
const MAX_ITEMS = 20;

const primary = "bg-primary text-primary-fg border-primary";
const iconButton = "text-muted-fg h-auto border-transparent bg-transparent p-1.5 shadow-none";

/** O que os agents passam a saber em toda conversa nova, por dono: só entra o que o usuário mandou guardar. */
export function MemoryPanel() {
  const { t } = useTranslation();
  const saved = useAgentPreferences();
  const suggested = useRuleSuggestions();
  const [selected, setSelected] = useState<RuleOwner>({ kind: "everywhere" });
  const rules = saved.data ?? [];
  const suggestions = suggested.data ?? [];
  const owners = useOwners([...rules, ...suggestions].map((item) => item.owner), selected);
  const key = ownerKey(selected);
  // As mais novas em cima.
  const list = rules.filter((rule) => ownerKey(rule.owner) === key).reverse();
  const pending = suggestions.filter((item) => ownerKey(item.owner) === key);
  const full = list.length >= MAX_ITEMS;
  const error = saved.error ?? suggested.error;
  return (
    <div className="flex min-w-0 flex-col gap-5">
      <div role="group" aria-label={t("memory.owners")} className="flex flex-wrap gap-1.5">
        {owners.map(({ owner, name }) => {
          const on = ownerKey(owner) === key;
          return (
            <Button key={ownerKey(owner)} type="button" aria-pressed={on} onClick={() => setSelected(owner)}
              className={cx("rounded-pill h-7 gap-1.5 px-3 text-xs shadow-none", on ? "bg-primary/10 border-primary" : "bg-transparent")}>
              <span className="max-w-48 truncate">{name}</span>
              <span className="text-muted-fg tabular-nums">{count(rules.filter((rule) => ownerKey(rule.owner) === ownerKey(owner)).length)}</span>
            </Button>
          );
        })}
      </div>
      {error && <p role="alert" className="text-failed text-sm">{error.message || t("memory.loadError")}</p>}
      {pending.length > 0 && (
        <SettingsGroup
          title={t(selected.kind === "everywhere" ? "memory.repeat" : "memory.suggestions", { count: pending.length })}
          description={t("memory.onlyOnClick")}
          boxClassName="border-cancelled/50 divide-cancelled/30 bg-cancelled/5 divide-dashed border-dashed"
        >
          {pending.map((item) => <SuggestionRow key={item.id} item={item} full={full} />)}
        </SettingsGroup>
      )}
      {selected.kind === "everywhere" && <FindRepeated />}
      <SettingsGroup title={t("memory.saved")} description={t(`memory.where.${selected.kind}`)}>
        {list.length > 0 ? (
          <ul aria-label={t("memory.list")} className="divide-line divide-y">
            {list.map((item) => <RuleRow key={item.id} item={item} />)}
          </ul>
        ) : saved.isSuccess && <p className="text-muted-fg px-3 py-2.5 text-sm">{t("memory.empty")}</p>}
        <NewRule key={key} owner={selected} full={full} />
      </SettingsGroup>
      <InConversation />
    </div>
  );
}

/**
 * Os donos que têm botão: "Em tudo" e o Assistente, sempre, e os projetos e bots que têm regra ou sugestão. O
 * projeto da tela e o dono escolhido aparecem mesmo sem nada: é o que deixa escrever a primeira regra e desfazer a última.
 */
function useOwners(used: RuleOwner[], selected: RuleOwner) {
  const { t } = useTranslation();
  const projects = useProjects().data ?? [];
  const bots = useBots().data ?? [];
  const here = useScreenProject(projects);
  const all: RuleOwner[] = [...used, selected, ...(here ? [{ kind: "project", id: here.id } as const] : [])];
  const unique = [...new Map(all.map((owner) => [ownerKey(owner), owner])).values()];
  const named = (kind: "project" | "bot", from: { id: string; name: string }[], removed: string) =>
    unique.flatMap((owner) => (owner.kind === kind ? [{ owner, name: from.find((item) => item.id === owner.id)?.name ?? removed }] : []))
      .sort((a, b) => a.name.localeCompare(b.name));
  return [
    { owner: { kind: "everywhere" } as RuleOwner, name: t("memory.everywhere") },
    ...named("project", projects, t("memory.removedProject")),
    { owner: { kind: "assistant" } as RuleOwner, name: t("memory.assistant") },
    ...named("bot", bots, t("memory.removedBot")),
  ];
}

/** De onde a regra veio: a data, a frase do usuário (`said`) ou, sem ela, quem propôs, e a conversa. */
function Origin({ item, source }: { item: Preference | PreferenceSuggestion; source: Preference["source"] }) {
  const { t } = useTranslation();
  return (
    <span className="text-muted-fg text-xs wrap-anywhere">
      {dayMonth(item.created_at)} · {item.said ? `“${item.said}”` : t(`memory.source.${source}`)}
      {item.task_id && <ConversationLink id={item.task_id} />}
    </span>
  );
}

/** Abre a conversa em que a regra nasceu e fecha as Configurações; se ela foi apagada, o link some. */
function ConversationLink({ id }: { id: string }) {
  const { t } = useTranslation();
  const task = useTask(id).data;
  if (!task) return null;
  return (
    <>
      {" · "}
      <DialogClose className="text-primary h-auto border-0 bg-transparent p-0 align-baseline text-xs font-normal shadow-none hover:underline"
        render={<Link to={conversationRoute(task)} params={{ taskId: task.id }} search={(s) => s} />}>
        {t("memory.openConversation")}
      </DialogClose>
    </>
  );
}

function SuggestionRow({ item, full }: { item: PreferenceSuggestion; full: boolean }) {
  const { t } = useTranslation();
  const accept = useAcceptRule();
  const dismiss = useDismissRule();
  const busy = accept.isPending || dismiss.isPending;
  return (
    <div className="@container px-3 py-2.5">
      <div className="flex flex-col gap-2 @md:flex-row @md:items-start @md:gap-4">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="text-sm wrap-anywhere">{item.text}</span>
          <Origin item={item} source="agent" />
        </div>
        <div className="flex shrink-0 gap-1.5">
          <Button type="button" className={primary} disabled={busy || full} aria-label={t("memory.keepLabel", { text: item.text })}
            onClick={() => accept.mutate({ id: item.id }, { onError: (e) => void toast.error(t("memory.keepError"), { description: e.message }) })}>
            {t("memory.keep")}
          </Button>
          <Button type="button" disabled={busy} aria-label={t("memory.dismissLabel", { text: item.text })}
            onClick={() => dismiss.mutate(item.id, { onError: (e) => void toast.error(t("memory.dismissError"), { description: e.message }) })}>
            {t("memory.dismiss")}
          </Button>
        </div>
      </div>
    </div>
  );
}

function RuleRow({ item }: { item: Preference }) {
  const { t } = useTranslation();
  const [editing, setEditing] = useState(false);
  const remove = useRemoveAgentPreference();
  const save = useSaveAgentPreference();
  // Pela promessa, e não pelos callbacks do `mutate`: a lista se relê antes de o `mutate` terminar, a linha sai da
  // tela e o aviso com o Desfazer se perderia.
  const forget = () =>
    void remove.mutateAsync(item.id).then(
      () => void toast.success(t("memory.forgotten"), {
        description: item.text,
        action: {
          label: t("memory.undo"),
          onAction: () => save.mutate({ text: item.text, owner: item.owner, said: item.said ?? undefined, task_id: item.task_id ?? undefined }),
        },
      }),
      (e: Error) => void toast.error(t("memory.forgetError"), { description: e.message }),
    );
  if (editing) {
    return (
      <li className="px-3 py-2.5">
        <RuleForm initial={item.text} label={t("memory.text")} onClose={() => setEditing(false)}
          onSave={async (text) => {
            await save.mutateAsync({ id: item.id, text });
            setEditing(false);
          }} />
      </li>
    );
  }
  return (
    <li className="flex items-start justify-between gap-3 px-3 py-2.5">
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="text-sm wrap-anywhere">{item.text}</span>
        <Origin item={item} source={item.source} />
      </div>
      <div className="flex shrink-0 gap-1">
        <Button type="button" onClick={() => setEditing(true)} className={iconButton}
          aria-label={t("memory.edit", { text: item.text })} title={t("memory.editShort")}>
          <PencilIcon aria-hidden className="size-3.5" />
        </Button>
        <Button type="button" onClick={forget} disabled={remove.isPending} className={iconButton}
          aria-label={t("memory.forget", { text: item.text })} title={t("memory.forgetShort")}>
          <TrashIcon aria-hidden className="size-3.5" />
        </Button>
      </div>
    </li>
  );
}

/** A última linha das guardadas: "Escrever uma regra", ou o aviso de que o dono já tem o máximo. */
function NewRule({ owner, full }: { owner: RuleOwner; full: boolean }) {
  const { t } = useTranslation();
  const [writing, setWriting] = useState(false);
  const save = useSaveAgentPreference();
  if (full) return <p className="text-muted-fg px-3 py-2.5 text-xs">{t("memory.full", { max: count(MAX_ITEMS) })}</p>;
  return (
    <div className="px-3 py-2">
      {writing ? (
        <RuleForm initial="" label={t("memory.new")} placeholder={t("memory.placeholder")} onClose={() => setWriting(false)}
          onSave={async (text) => {
            await save.mutateAsync({ text, owner });
            setWriting(false);
          }} />
      ) : (
        <Button type="button" onClick={() => setWriting(true)} className="text-primary h-auto border-transparent bg-transparent px-0 py-0.5 shadow-none">
          {t("memory.write")}
        </Button>
      )}
    </div>
  );
}

/** Abre uma conversa com o Assistente (ADR 0039) pedindo para ele propor, com a prova, o que o usuário repete. */
function FindRepeated() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const submit = useSubmitTask();
  const { agent } = useUserSettings();
  // O clique fecha as Configurações; o resto segue sem a tela, e o erro aparece num aviso.
  const find = async () => {
    try {
      const { preset, cwd } = await api.openAssistant({ agent });
      const task = await submit.mutateAsync({
        agent: preset.agent,
        prompt: t("memory.findPrompt"),
        cwd,
        autonomy: preset.autonomy,
        preset_id: preset.id,
        chat: true,
        meta: { [ASSISTANT_ROLE]: ASSISTANT_CONVERSATION },
      });
      void navigate({ to: conversationRoute(task), params: { taskId: task.id }, search: (s) => s });
    } catch (e) {
      toast.error(t("memory.findError"), { description: e instanceof Error ? e.message : String(e) });
    }
  };
  return (
    <div className="flex flex-col items-start gap-1">
      <DialogClose onClick={() => void find()}>
        <SearchIcon aria-hidden className="size-3.5" /> {t("memory.find")}
      </DialogClose>
      <p className="text-muted-fg text-[13px]">{t("memory.findHint")}</p>
    </div>
  );
}

/** As duas chaves da memória, guardadas no daemon (`MemorySettings`). */
function InConversation() {
  const { t } = useTranslation();
  const loaded = useMemorySettings();
  const save = useSaveMemorySettings();
  const settings = save.isPending ? save.variables : loaded.data;
  const error = save.error ?? loaded.error;
  const row = (key: "start" | "suggestions", label: string, hint: string) => (
    <SettingLine inline label={label} hint={hint}>
      <Switch aria-label={label} checked={settings?.[key] ?? false} disabled={!settings || save.isPending}
        onCheckedChange={(on) => settings && save.mutate({ ...settings, [key]: on })}>
        <SwitchThumb />
      </Switch>
    </SettingLine>
  );
  return (
    <SettingsGroup title={t("memory.chat")}>
      {row("start", t("memory.start"), t("memory.startHint"))}
      {row("suggestions", t("memory.suggest"), t("memory.suggestHint"))}
      {error && <p role="alert" className="text-failed px-3 py-2 text-xs">{error.message}</p>}
    </SettingsGroup>
  );
}
