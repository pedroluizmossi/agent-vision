import { useState } from "react";
import { useTranslation } from "react-i18next";
import { BookmarkPlusIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { toast } from "@ui-sdk/react/toast";
import type { TemplateInput } from "@/api";
import { useSaveTemplate, useTemplates } from "@/lib/daemon";
import { defineControl } from "@/lib/control-actions";

const saveAction = defineControl("saveTemplatePopover.save", "contextMenu.actions");


/** Salvar o formulário como modelo; com o nome de um modelo que já existe, atualiza ele. */
export function SaveTemplatePopover({ prompt, template }: { prompt: string; template: (name: string) => TemplateInput }) {
  const { t } = useTranslation();
  const { data: templates = [] } = useTemplates();
  const saveTemplate = useSaveTemplate();
  const [saveOpen, setSaveOpen] = useState(false);
  const [templateName, setTemplateName] = useState("");
  const existingTemplate = templates.find((tpl) => tpl.name.toLowerCase() === templateName.trim().toLowerCase());
  const storeTemplate = async () => {
    try {
      const saved = await saveTemplate.mutateAsync({ id: existingTemplate?.id ?? null, input: template(templateName) });
      setSaveOpen(false);
      toast.success(t("templates.saved", { name: saved.name }));
    } catch (e) {
      toast.error(t("templates.saveError"), { description: e instanceof Error ? e.message : undefined });
    }
  };

  return (
    <Popover open={saveOpen} onOpenChange={(next) => {
      if (next) setTemplateName(templates.find((tpl) => tpl.prompt === prompt)?.name ?? "");
      setSaveOpen(next);
    }}>
      <PopoverTrigger disabled={!prompt.trim()}>
        <BookmarkPlusIcon aria-hidden /> {t("templates.save")}
      </PopoverTrigger>
      <PopoverContent className="flex w-72 flex-col gap-3">
        <PopoverTitle className="font-medium">{t("templates.save")}</PopoverTitle>
        <Field>
          <FieldLabel>{t("templates.name")}</FieldLabel>
          <Input value={templateName} onChange={(e) => setTemplateName(e.currentTarget.value)}
            placeholder={t("templates.namePlaceholder")} />
          <FieldDescription>
            {existingTemplate ? t("templates.overwrite") : t("templates.saveHint")}
          </FieldDescription>
        </Field>
        <Button type="button"
          className="bg-primary text-primary-fg border-primary" {...saveAction.button(() => void storeTemplate(), { disabled: !templateName.trim() || saveTemplate.isPending })}>
          {t(existingTemplate ? "templates.update" : "templates.saveConfirm")}
        </Button>
      </PopoverContent>
    </Popover>
  );
}
