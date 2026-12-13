import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle, AlertDialogTrigger } from "@ui-sdk/react/alert-dialog";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { Bot } from "@/api";
import { useDeleteBot, useSaveBot, usePresets, useProjects } from "@/lib/daemon";
import { botInputOf } from "@/lib/bots";
import { defineControl } from "@/lib/control-actions";

const confirmAction = defineControl("botActions.confirm", "bots.delete.confirm");


export function useBotPause(bot: Bot) {
  const save = useSaveBot();
  const known = { presets: usePresets().data, projects: useProjects().data };
  const toggle = () => save.mutate({ id: bot.id, input: { ...botInputOf(bot, known), paused: !bot.paused } });
  return { known, save, toggle };
}

export function DeleteBot({ bot, dismiss }: { bot: Bot; dismiss?: () => void }) {
  const { t } = useTranslation();
  const remove = useDeleteBot();
  const navigate = useNavigate();
  return (
    <AlertDialog open={dismiss ? true : undefined} onOpenChange={(next) => { if (!next) dismiss?.(); }}>
      {!dismiss && <AlertDialogTrigger aria-label={t("docbot.settings.delete", { name: bot.name })} title={t("docbot.settings.delete", { name: bot.name })}>
        <Trash2Icon aria-hidden className="size-4" />
      </AlertDialogTrigger>}
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("bots.delete.title", { name: bot.name })}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{t("bots.delete.hint")}</AlertDialogDescription>
        {remove.error && <p role="alert" className="text-failed text-sm">{remove.error.message}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("docbot.cancel")}</AlertDialogClose>
          <Button className="text-failed"
            {...confirmAction.button(() => void remove.mutateAsync(bot.id).then(() => dismiss ? dismiss() : void navigate({ to: "/bots" }), () => undefined), { disabled: remove.isPending, confirm: t("bots.delete.title", { name: bot.name }) })}>
            {t("bots.delete.confirm")}
          </Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
