import { useTranslation } from "react-i18next";
import { LayoutTemplateIcon } from "lucide-react";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import type { TaskTemplate } from "@/api";
import { useTemplates } from "@/lib/daemon";
import { AGENT_BRAND } from "@/lib/brands";
import { BrandDot } from "@/components/StatusBadge";
import { defineControl } from "@/lib/control-actions";

const useAction = defineControl("templateMenu.use", "templates.use");


/** "Usar modelo": preenche o formulário com um modelo salvo. */
export function TemplateMenu({ onPick }: { onPick: (template: TaskTemplate) => void }) {
  const { t } = useTranslation();
  const { data: templates = [] } = useTemplates();
  if (templates.length === 0) return null;
  return (
    <Menu {...useAction.menu((value) => {
      const template = templates.find((tpl) => tpl.id === value);
      if (template) onPick(template);
    })}>
      <MenuTrigger className="shrink-0">
        <LayoutTemplateIcon aria-hidden /> {t("templates.use")}
      </MenuTrigger>
      <MenuContent className="min-w-56">
        {templates.map((template) => (
          <MenuItem key={template.id} value={template.id}>
            <BrandDot brand={AGENT_BRAND[template.agent]} />
            {template.name}
          </MenuItem>
        ))}
      </MenuContent>
    </Menu>
  );
}
