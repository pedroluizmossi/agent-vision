import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Textarea } from "@ui-sdk/react/textarea";
import { ToolbarButton } from "@ui-sdk/react/toolbar";
import { MessageSquareIcon } from "lucide-react";
import type { Task } from "@/api";
import { canMessage } from "@/lib/bulk";
import { useBulkMessage } from "@/lib/task-actions";
import { defineControl } from "@/lib/control-actions";

const messageSendAction = defineControl("bulkMessage.messageSend", "board.bulk.messageSend");


/** Mesma mensagem para várias tarefas paradas (ex.: "rode os testes"), cada uma na sua conversa. */
export function BulkMessage({ tasks, disabled, onDone }: { tasks: Task[]; disabled: boolean; onDone: (ids: string[]) => void }) {
  const { t } = useTranslation();
  const send = useBulkMessage();
  const [open, setOpen] = useState(false);
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const n = tasks.filter(canMessage).length;
  const submit = async () => {
    if (!text.trim()) return;
    setSending(true);
    try {
      const result = await send(text, tasks);
      onDone(result.done.map((task) => task.id));
      setText("");
      setOpen(false);
    } finally {
      setSending(false);
    }
  };
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger disabled={disabled || n === 0} render={<ToolbarButton />}>
        <MessageSquareIcon aria-hidden className="size-3.5" />
        {t("board.bulk.message", { n })}
      </PopoverTrigger>
      <PopoverContent className="flex w-80 flex-col gap-2">
        <PopoverTitle className="text-sm font-medium">{t("board.bulk.messageTitle", { count: n })}</PopoverTitle>
        <Textarea
          autoFocus
          rows={3}
          aria-label={t("board.bulk.messageLabel")}
          value={text}
          onValueChange={setText}
          submitShortcut="mod+enter"
          onSubmit={() => void submit()}
          placeholder={t("board.bulk.messagePlaceholder")}
        />
        <Button {...messageSendAction.button(() => void submit(), { disabled: sending || !text.trim() })} className="bg-primary text-primary-fg border-primary">
          {t("board.bulk.messageSend")}
        </Button>
      </PopoverContent>
    </Popover>
  );
}
