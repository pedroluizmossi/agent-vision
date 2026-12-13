import { useEffect, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import type { Bot } from "@/api";
import { isTarget } from "@/lib/action-target";
import { invalidateActions, useActionHandler } from "@/lib/actions";
import { botOf } from "@/lib/actions/bots";
import { DeleteBot, useBotPause } from "./bots/BotActions";

/** Quem executa as ações de bot (`lib/actions/bots.ts`), montado uma vez no shell. */
export function BotActionHost() {
  const navigate = useNavigate();
  const { pause, pausing } = useBotPause();
  const [deleting, setDeleting] = useState<Bot>();
  useEffect(() => { invalidateActions(); }, [pausing]);

  useActionHandler("bot.history", ({ payload }) => {
    if (!isTarget(payload, "bot")) return false;
    void navigate({ to: "/bots/$botId", params: { botId: payload.id }, search: { tab: "history" } });
  });
  useActionHandler("bot.togglePause", (ctx) => {
    const bot = botOf(ctx);
    if (!bot) return false;
    pause(bot);
  }, (ctx) => botOf(ctx)?.id !== pausing);
  useActionHandler("bot.delete", (ctx) => {
    const bot = botOf(ctx);
    if (!bot) return false;
    setDeleting(bot);
  });

  return deleting && <DeleteBot key={deleting.id} bot={deleting} dismiss={() => setDeleting(undefined)} />;
}
