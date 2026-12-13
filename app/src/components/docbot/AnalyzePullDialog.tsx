import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { PlusIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { runAction, useDialogAction } from "@/lib/actions";
import { useAnalyzeDocPull, useBots } from "@/lib/daemon";
import { reviewsDocs } from "@/lib/bots";
import { parsePullUrl, pullLabel } from "@/lib/docbot";

/**
 * "Analisar documentação de um PR": cola a URL, escolhe o bot (o da tela, quando veio de uma) e abre o
 * parecer, que se atualiza sozinho enquanto a análise roda. Aberto pela ação `docbot.analyze`.
 */
export function AnalyzePullDialog() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [open, setOpen] = useState(false);
  const [botId, setBotId] = useState<string | null>(null);
  const [url, setUrl] = useState("");
  const [error, setError] = useState<string | null>(null);
  const bots = useBots(open);
  const analyze = useAnalyzeDocPull();

  useDialogAction("docbot.analyze", (payload) => {
    const request = payload as { botId?: unknown } | undefined;
    setBotId(typeof request?.botId === "string" ? request.botId : null);
    setUrl("");
    setError(null);
    setOpen(true);
  });

  // Só os bots que revisam documentação (o da tela vale sempre, mesmo sem o gatilho ligado).
  const list = (bots.data ?? []).filter((b) => reviewsDocs(b) || b.id === botId);
  const selected = list.find((b) => b.id === botId) ?? list.find((b) => !b.paused) ?? list[0];
  const pull = parsePullUrl(url);

  const submit = async () => {
    if (!selected || !url.trim()) return;
    setError(null);
    try {
      const { request } = await analyze.mutateAsync({ botId: selected.id, url: url.trim() });
      setOpen(false);
      void navigate({ to: "/bots/$botId", params: { botId: selected.id }, search: { request: request.id } });
    } catch (e) {
      setError(e instanceof Error ? e.message : t("docbot.analyze.error"));
    }
  };

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogBackdrop />
      <DialogContent className="modal-sm gap-4">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">{t("docbot.analyze.title")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t("docbot.analyze.description")}</DialogDescription>
        </div>
        {bots.isError && <p role="alert" className="text-failed text-sm">{bots.error.message}</p>}
        {bots.isSuccess && list.length === 0 ? (
          <div className="flex flex-col items-start gap-2">
            <p className="text-muted-fg text-sm">{t("docbot.analyze.noBots")}</p>
            <DialogClose onClick={() => runAction("bots.new", { template: "docs_review" })}>
              <PlusIcon aria-hidden className="size-4" /> <span>{t("docbot.analyze.createBot")}</span>
            </DialogClose>
          </div>
        ) : (
          <form
            className="flex flex-col gap-4"
            onSubmit={(e) => {
              e.preventDefault();
              void submit();
            }}
          >
            {list.length > 1 && (
              <Field>
                <FieldLabel>{t("docbot.analyze.bot")}</FieldLabel>
                <Select
                  value={selected?.id ?? null}
                  items={list.map((b) => ({ value: b.id, label: b.paused ? t("docbot.analyze.pausedBot", { name: b.name }) : b.name }))}
                  onValueChange={(v) => typeof v === "string" && setBotId(v)}
                >
                  <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
                  <SelectContent>
                    {list.map((b) => (
                      <SelectItem key={b.id} value={b.id}>{b.paused ? t("docbot.analyze.pausedBot", { name: b.name }) : b.name}</SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </Field>
            )}
            <Field>
              <FieldLabel>{t("docbot.analyze.url")}</FieldLabel>
              <Input
                value={url}
                onChange={(e) => setUrl(e.currentTarget.value)}
                placeholder="https://github.com/acme/api/pull/42"
                autoComplete="off"
                spellCheck={false}
                className="font-mono"
              />
              <FieldDescription>
                {pull ? t("docbot.analyze.recognized", { pull: pullLabel(pull) }) : t("docbot.analyze.urlHint")}
              </FieldDescription>
            </Field>
            {selected?.paused && <p className="text-cancelled text-sm">{t("docbot.analyze.pausedHint")}</p>}
            {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
            <div className="flex justify-end gap-2">
              <DialogClose>{t("docbot.cancel")}</DialogClose>
              <Button
                type="submit"
                disabled={!selected || !url.trim() || analyze.isPending}
                className="bg-primary text-primary-fg border-primary"
              >
                {analyze.isPending ? t("docbot.analyze.starting") : t("docbot.analyze.submit")}
              </Button>
            </div>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}
