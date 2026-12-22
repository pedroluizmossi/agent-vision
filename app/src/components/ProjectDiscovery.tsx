import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, FolderIcon, MinusIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Input } from "@ui-sdk/react/input";
import { toast } from "@ui-sdk/react/toast";
import type { DiscoveredProject, Project, ProjectDiscoveryResult } from "@/api";
import { useAddProjects, useProjects } from "@/lib/daemon";
import { count } from "@/lib/format";
import { relativeTo, samePath } from "@/lib/paths";
import { folderItems, folderTree, type FolderNode } from "@/lib/project-tree";

/** Os projetos achados dentro de uma pasta, na árvore do disco, para cadastrar vários de uma vez. */
export function ProjectDiscovery({ result, onAdded, onAddFolder, onBack, busy }: {
  result: ProjectDiscoveryResult;
  onAdded: (projects: Project[]) => void;
  /** Cadastra só a pasta escolhida, como um projeto. */
  onAddFolder: () => void;
  onBack: () => void;
  busy: boolean;
}) {
  const { t, i18n } = useTranslation();
  const registered = useProjects().data ?? [];
  const addProjects = useAddProjects();
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [query, setQuery] = useState("");
  const isRegistered = (found: DiscoveredProject) => registered.some((p) => samePath(p.path, found.path));

  const tree = useMemo(() => {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    const shown = result.projects.filter((p) => {
      const path = (relativeTo(p.path, result.path) ?? p.path).toLowerCase();
      return words.every((word) => path.includes(word));
    });
    return folderTree(shown.map((item) => ({ item, path: item.path, name: item.name })), i18n.resolvedLanguage);
  }, [result, query, i18n.resolvedLanguage]);
  const visible = folderItems(tree);

  const toggle = (paths: string[], on: boolean) => setChosen((old) => {
    const next = new Set(old);
    for (const path of paths) {
      if (on) next.add(path);
      else next.delete(path);
    }
    return next;
  });

  const add = async () => {
    const { added, failed } = await addProjects.mutateAsync([...chosen]);
    if (failed.length > 0) {
      toast.error(t("projects.addManyError", { count: failed.length }), {
        description: failed.map((f) => `${f.path}: ${f.message}`).join("\n"),
      });
      setChosen(new Set(failed.map((f) => f.path)));
    }
    if (added.length > 0) {
      toast.success(t("projects.addedMany", { count: added.length }));
      if (failed.length === 0) onAdded(added);
    }
  };

  const folder = (node: FolderNode<DiscoveredProject>) => (
    <li key={node.path}>
      <Pick label={node.name} title={node.path} folder items={folderItems(node).filter((p) => !isRegistered(p))}
        chosen={chosen} toggle={toggle} />
      <ul className="border-line ms-2 border-s ps-3">{level(node)}</ul>
    </li>
  );
  const level = (node: FolderNode<DiscoveredProject>) => [
    ...node.folders.map(folder),
    ...[...node.own, ...node.items].map((item) => (
      <li key={item.path}>
        <Pick label={item.name} title={item.path} items={isRegistered(item) ? [] : [item]} chosen={chosen} toggle={toggle}
          note={isRegistered(item) ? t("projects.alreadyAdded") : item.git ? undefined : t("projects.noGitRepo")} />
      </li>
    )),
  ];

  return (
    <div className="flex min-w-0 flex-col gap-3">
      <div className="flex min-w-0 flex-col gap-1">
        <h3 className="text-sm font-semibold">{t("projects.found", { count: result.projects.length })}</h3>
        <code className="text-muted-fg truncate font-mono text-xs" title={result.path}>{result.path}</code>
      </div>
      <Input autoFocus value={query} onValueChange={setQuery} aria-label={t("projects.filterFound")}
        placeholder={t("projects.filterFound")} spellCheck={false} className="text-sm" />
      <div className="border-line h-96 max-h-[max(6rem,calc(100dvh-24rem))] overflow-y-auto rounded-md border p-2">
        {visible.length === 0 ? (
          <p role="status" className="text-muted-fg p-2 text-sm">{t("projects.noneFound")}</p>
        ) : (
          <>
            <Pick label={t("projects.selectAll")} folder items={visible.filter((p) => !isRegistered(p))} chosen={chosen} toggle={toggle} />
            <ul aria-label={t("projects.foundList")} className="border-line mt-1 border-t pt-1">{level(tree)}</ul>
          </>
        )}
      </div>
      {result.truncated && <p role="status" className="text-muted-fg text-xs">{t("projects.foundTruncated")}</p>}
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" onClick={onBack} disabled={addProjects.isPending} className="me-auto">{t("projects.back")}</Button>
        <Button type="button" onClick={onAddFolder} disabled={busy || addProjects.isPending}>{t("projects.addOnlyFolder")}</Button>
        <Button type="button" onClick={() => void add()} disabled={chosen.size === 0 || busy || addProjects.isPending}
          className="bg-primary text-primary-fg border-primary">
          {addProjects.isPending ? t("projects.adding") : t("projects.addMany", { count: chosen.size })}
        </Button>
      </div>
    </div>
  );
}

/** Uma linha: marca o projeto ou, na pasta, todos os de dentro que ainda não foram cadastrados. */
function Pick({ label, title, items, chosen, toggle, folder, note }: {
  label: string;
  title?: string;
  items: DiscoveredProject[];
  chosen: ReadonlySet<string>;
  toggle: (paths: string[], on: boolean) => void;
  folder?: boolean;
  note?: string;
}) {
  const paths = items.map((p) => p.path);
  const on = paths.filter((path) => chosen.has(path)).length;
  const checked = on === 0 ? false : on === paths.length ? true : "indeterminate";
  return (
    <label title={title} className="hover:bg-muted flex min-w-0 items-center gap-2 rounded-md px-1.5 py-1 text-sm">
      <Checkbox aria-label={title ?? label} checked={checked} disabled={paths.length === 0}
        onCheckedChange={() => toggle(paths, checked !== true)}>
        <CheckboxIndicator>{(state) => state.indeterminate ? <MinusIcon aria-hidden /> : <CheckIcon aria-hidden />}</CheckboxIndicator>
      </Checkbox>
      {folder && title && <FolderIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />}
      <span className={folder ? "min-w-0 truncate font-medium" : "min-w-0 truncate"}>{label}</span>
      {folder && <span className="text-muted-fg shrink-0 text-xs tabular-nums">{count(paths.length)}</span>}
      {note && <span className="text-muted-fg ms-auto shrink-0 text-xs">{note}</span>}
    </label>
  );
}
