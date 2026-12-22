import { useTranslation } from "react-i18next";
import {
  Select, SelectContent, SelectEmpty, SelectGroup, SelectGroupLabel, SelectInput, SelectItem, SelectList, SelectTrigger,
  SelectValue,
} from "@ui-sdk/react/select";
import type { Project } from "@/api";
import { cx } from "@/lib/cx";
import { folderSections, folderTree, type FolderSection } from "@/lib/project-tree";
import { useUserSettings } from "@/lib/settings-context";

/** Com poucos projetos a lista inteira cabe na tela: a busca só ocuparia espaço. */
const SEARCH_FROM = 8;

/** Os projetos por pasta, como na lateral; com as pastas desligadas lá, uma seção só, sem título. */
export function useProjectSections(projects: Project[]): FolderSection<Project>[] {
  const { i18n } = useTranslation();
  const locale = i18n.resolvedLanguage;
  if (!useUserSettings().sidebarFolders) {
    return [{ path: "", name: "", items: [...projects].sort((a, b) => a.name.localeCompare(b.name, locale)) }];
  }
  return folderSections(folderTree(projects.map((item) => ({ item, path: item.path, name: item.name })), locale));
}

/** Seletor de projeto agrupado pelas pastas do disco, com busca quando há muitos. */
export function ProjectSelect({ projects, value, onChange, label, placeholder, className }: {
  projects: Project[];
  value: string | null;
  onChange: (id: string) => void;
  /** Nome acessível, quando não há um `FieldLabel` em volta. */
  label?: string;
  placeholder?: string;
  className?: string;
}) {
  const { t } = useTranslation();
  const sections = useProjectSections(projects);
  return (
    <Select
      value={value}
      onValueChange={(next) => typeof next === "string" && onChange(next)}
      items={projects.map((p) => ({ value: p.id, label: p.name }))}
      placeholder={placeholder}
    >
      <SelectTrigger aria-label={label} className={cx("min-w-0 justify-between", className)}>
        <SelectValue className="min-w-0 truncate" />
      </SelectTrigger>
      <SelectContent className="max-w-[min(28rem,90vw)]">
        {projects.length >= SEARCH_FROM && (
          <>
            <SelectInput aria-label={t("services.searchProjects")} placeholder={t("services.searchProjects")} />
            <SelectEmpty>{t("settings.emptyOptions")}</SelectEmpty>
          </>
        )}
        <SelectList className="max-h-[min(20rem,48dvh)] overflow-y-auto">
          {sections.map((section) => (
            <SelectGroup key={section.path}>
              {section.name && <SelectGroupLabel title={section.path}>{section.name}</SelectGroupLabel>}
              {section.items.map((p) => (
                <SelectItem key={p.id} value={p.id} label={p.name} title={p.path}>{p.name}</SelectItem>
              ))}
            </SelectGroup>
          ))}
        </SelectList>
      </SelectContent>
    </Select>
  );
}
