import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import type { Bot } from "@/api";
import { EntityAvatar } from "@/components/EntityAvatar";
import { PRIMARY } from "@/components/bots/BotsArea";
import { runAction } from "@/lib/actions";
import { useBots, usePresets, useProjects, useRunBot } from "@/lib/daemon";
import { projectName } from "@/lib/bot-links";

/** O projeto em que o bot roda sem escolha: o da casa, senão a origem do primeiro vínculo. */
export const homeOf = (bot: Pick<Bot, "home_project" | "links">) => bot.home_project ?? bot.links[0]?.from_project ?? null;

/**
 * "Pedir ao bot": o pedido e, se quiser, outro projeto. A execução abre como tarefa comum, que o app mostra em
 * seguida. Funciona com o bot pausado (o pedido direto sempre vale).
 */
export function AskBotDialog({ open, botId: initialBot, prompt: initialPrompt, projectId: initialProject, droppedAttachments, onSent, onClose }: {
  open: boolean;
  botId?: string;
  /** O texto já escrito em outro lugar (o Delegar), para não digitar de novo. */
  prompt?: string;
  /** O projeto de onde o pedido saiu; vale sobre o projeto da casa do bot. */
  projectId?: string;
  /** Quantos anexos ficaram no Delegar: o pedido a um bot só leva o texto. */
  droppedAttachments?: number;
  /** Depois do envio (o Delegar limpa o rascunho). */
  onSent?: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const bots = useBots(open);
  const projects = useProjects();
  const presets = usePresets();
  const runBot = useRunBot();
  const [botId, setBotId] = useState<string | undefined>(initialBot);
  const [prompt, setPrompt] = useState(initialPrompt ?? "");
  const [projectId, setProjectId] = useState<string | null>(initialProject ?? null);
  const [error, setError] = useState<string | null>(null);
  // Um por abertura do diálogo: um segundo envio (clique duplo, Ctrl+Enter de novo) devolve a mesma tarefa.
  const [clientRef] = useState(() => `ask-${crypto.randomUUID()}`);

  const list = bots.data ?? [];
  const bot = list.find((b) => b.id === botId) ?? (list.length === 1 ? list[0] : undefined);
  const home = bot ? homeOf(bot) : null;
  const project = projectId ?? home;
  const preset = presets.data?.find((p) => p.id === bot?.preset_id);
  // Os projetos dos vínculos primeiro: é onde o bot costuma trabalhar.
  const linked = new Set(bot ? [bot.home_project, ...bot.links.flatMap((l) => [l.from_project, l.to_project])].filter(Boolean) : []);
  const projectItems = [...(projects.data ?? [])]
    .sort((a, b) => Number(linked.has(b.id)) - Number(linked.has(a.id)))
    .map((p) => ({ value: p.id, label: p.name }));
  const canSend = !!bot && !!project && (prompt.trim() !== "" || !!bot.instructions?.trim());

  const submit = async () => {
    if (!bot || !canSend || runBot.isPending) return;
    setError(null);
    try {
      const task = await runBot.mutateAsync({
        botId: bot.id,
        input: { prompt: prompt.trim(), source: "manual", client_ref: clientRef, ...(project && project !== home ? { project_id: project } : {}) },
      });
      onSent?.();
      onClose();
      void navigate({ to: "/tasks/$taskId", params: { taskId: task.id } });
    } catch (e) {
      setError(e instanceof Error ? e.message : t("bots.ask.error"));
    }
  };

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop />
      <DialogContent className="modal-sm gap-4">
        <div className="flex items-start gap-3">
          {bot && <EntityAvatar avatar={bot.avatar} name={bot.name} size="lg" />}
          <div className="min-w-0 space-y-1">
            <DialogTitle className="text-lg font-semibold">{bot ? t("bots.ask.titleBot", { name: bot.name }) : t("bots.ask.title")}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">
              {bot
                ? t("bots.ask.description", { agent: preset?.name ?? t("bots.summary.defaultAgent") })
                : t("bots.ask.chooseHint")}
            </DialogDescription>
          </div>
        </div>
        {bots.isError && <p role="alert" className="text-failed text-sm">{bots.error.message}</p>}
        {bots.isSuccess && list.length === 0 ? (
          <div className="flex flex-col items-start gap-2">
            <p className="text-muted-fg text-sm">{t("bots.ask.noBots")}</p>
            <DialogClose onClick={() => runAction("bots.new")}>{t("bots.action.new")}</DialogClose>
          </div>
        ) : (
          <form
            className="flex flex-col gap-4"
            onSubmit={(e) => {
              e.preventDefault();
              void submit();
            }}
          >
            {(!initialBot || (bots.isSuccess && !list.some((b) => b.id === initialBot))) && list.length > 1 && (
              <Field>
                <FieldLabel>{t("bots.ask.bot")}</FieldLabel>
                <Select value={bot?.id ?? null} items={list.map((b) => ({ value: b.id, label: b.name }))} placeholder={t("schedules.what.chooseBot")}
                  onValueChange={(v) => {
                    if (typeof v !== "string") return;
                    setBotId(v);
                    setProjectId(initialProject ?? null);
                  }}>
                  <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
                  <SelectContent>
                    {list.map((b) => (
                      <SelectItem key={b.id} value={b.id}>
                        <span className="flex items-center gap-2"><EntityAvatar avatar={b.avatar} name={b.name} size="xs" /> {b.name}</span>
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </Field>
            )}
            <Field>
              <FieldLabel>{t("bots.ask.prompt")}</FieldLabel>
              <Textarea
                rows={5}
                value={prompt}
                onChange={(e) => setPrompt(e.currentTarget.value)}
                placeholder={t("bots.ask.promptPlaceholder")}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
                    e.preventDefault();
                    void submit();
                  }
                }}
              />
              <FieldDescription>{bot?.instructions?.trim() ? t("bots.ask.promptHintMission") : t("bots.ask.promptHint")}</FieldDescription>
            </Field>
            <Field>
              <FieldLabel>{t("bots.ask.project")}</FieldLabel>
              <Select value={project} items={projectItems} placeholder={t("botLinks.link.chooseProject")}
                onValueChange={(v) => typeof v === "string" && setProjectId(v)}>
                <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
                <SelectContent>
                  {projectItems.map((p) => <SelectItem key={p.value} value={p.value}>{p.label}</SelectItem>)}
                </SelectContent>
              </Select>
              {bot && (
                <FieldDescription>
                  {home ? t("bots.ask.projectHint", { project: projectName(projects.data, home) }) : t("bots.ask.projectHintNone")}
                </FieldDescription>
              )}
            </Field>
            {bot?.paused && <p className="text-muted-fg text-sm">{t("bots.ask.pausedHint")}</p>}
            {droppedAttachments && <p className="text-cancelled text-sm">{t("bots.ask.droppedAttachments", { count: droppedAttachments })}</p>}
            {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
            <div className="flex justify-end gap-2">
              <DialogClose>{t("botLinks.cancel")}</DialogClose>
              <Button type="submit" disabled={!canSend || runBot.isPending} className={PRIMARY}>
                {runBot.isPending ? t("bots.ask.sending") : t("bots.ask.submit")}
              </Button>
            </div>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}
