import { createContext, useContext, useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Textarea } from "@ui-sdk/react/textarea";
import type { PluginBlock, PluginInteraction } from "@/api";
import { defineControl } from "@/lib/control-actions";

const insertDraftAction = defineControl("pluginCompose.insertDraft", "plugins.insertDraft");
const sendCurrentAction = defineControl("pluginCompose.sendCurrent", "plugins.sendCurrent");


export type ComposeTarget = { insert: (text: string) => void; submit?: (text: string) => Promise<unknown> };
export const ComposeContext = createContext<ComposeTarget | null>(null);

// Só o hospedeiro escolhe a conversa. O plugin propõe texto, nunca dispara o envio.
export function PluginCompose({ block, send, busy }: {
  block: Extract<PluginBlock, { type: "compose" }>;
  send: (input: PluginInteraction) => void;
  busy: boolean;
}) {
  const { t } = useTranslation();
  const target = useContext(ComposeContext);
  const [text, setText] = useState(block.prompt);
  const submit = useMutation({
    mutationFn: async () => {
      if (!target?.submit || !block.delegate) return;
      await target.submit(text);
      send({ id: block.id, values: {} });
    },
  });
  if (!target) return null;
  const disabled = busy || submit.isPending || submit.isSuccess || !text.trim();
  return <div className="grid gap-2">
    <Textarea aria-label={t("plugins.reviewText")} rows={6} value={text} onChange={(e) => setText(e.target.value)} />
    <Button {...insertDraftAction.button(() => target.insert(text), { disabled: disabled })}>{t("plugins.insertDraft")}</Button>
    {target.submit && block.delegate && <Button {...sendCurrentAction.button(() => submit.mutate(), { disabled: disabled })}
      className="bg-primary text-primary-fg">{t("plugins.sendCurrent")}</Button>}
    {submit.isError && <p role="alert" className="text-failed">{submit.error.message}</p>}
  </div>;
}
