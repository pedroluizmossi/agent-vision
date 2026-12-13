import { Fragment, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { createMenuController, Menu, MenuContent, MenuContextTrigger, MenuItem, MenuSeparator } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import type { PluginMenuContext } from "@/api";
import { getAction, runAction } from "@/lib/actions";
import { resolveMenu, type MenuTarget } from "@/lib/context-menus/registry";
import { usePluginActions } from "../PluginActions";
import i18n from "@/lib/i18n";

export async function copyText(text: string, success = "task.copied") {
  try {
    await navigator.clipboard.writeText(text);
    toast.success(i18n.t(success));
  } catch (error) {
    toast.error(i18n.t("sidebar.copyError"), { description: String(error) });
  }
}

function pluginTarget(target: MenuTarget): { task?: string; context?: PluginMenuContext } | undefined {
  switch (target.kind) {
    case "project": return target.project && { context: { surface: "project", project_id: target.project.id } };
    case "task": return { task: target.task.id };
    case "session": return target.projectId ? { context: { surface: "session", project_id: target.projectId,
      resource: { kind: "session", agent: target.session.agent, id: target.session.id } } } : undefined;
    case "file": return {
      task: target.scope.kind === "task" ? target.scope.id : undefined,
      context: { surface: "file", project_id: target.scope.kind === "project" ? target.scope.id : undefined,
        resource: { kind: "file", path: target.path } },
    };
  }
}

export function MenuItems({ target, extra }: { target: MenuTarget; extra?: ReactNode }) {
  const { t } = useTranslation();
  const items = resolveMenu(target);
  const danger = items.findIndex((item) => item.destructive);
  const additions = (Array.isArray(extra) ? extra.length > 0 : !!extra) && <><MenuSeparator />{extra}</>;
  return <>
    {items.map(({ id, group, disabled, destructive, confirm }, index) => {
      const action = getAction(id)!;
      const Icon = action.icon;
      return <Fragment key={id}>
        {index === danger && additions}
        {index > 0 && (index === danger || group !== items[index - 1].group) && <MenuSeparator />}
        <MenuItem disabled={disabled}
          data-agent-confirm={confirm ? t(confirm) : undefined}
          className={destructive ? "text-failed" : undefined}
          onSelect={() => { runAction(id, target); }}>
          {Icon && <Icon aria-hidden className="size-3.5" />}
          {t(action.title)}
        </MenuItem>
      </Fragment>;
    })}
    {danger < 0 && additions}
  </>;
}

/** Mantém o conteúdo fora do link ou botão. Só monta as opções ao abrir o menu. */
export function ActionMenu({ target, children, className = "contents", extra }: {
  target: MenuTarget; children: ReactNode; className?: string; extra?: ReactNode;
}) {
  return <ContextRoot message={target.kind === "message"} className={className}
    content={(open, code) => <ActionContent target={target} open={open} code={code} extra={extra} />}>
    {children}
  </ContextRoot>;
}

export function ActionContent({ target, open, code, extra }: {
  target: MenuTarget; open: boolean; code?: string; extra?: ReactNode;
}) {
  const source = pluginTarget(target);
  const current: MenuTarget = code && target.kind === "message"
    ? { kind: "code", text: code, cwd: target.cwd, copy: copyText } : target;
  const body = open && <MenuItems target={current} extra={code ? undefined : extra} />;
  return source ? <PluginContent source={source} open={open}>{body}</PluginContent>
    : <MenuContent className="min-w-44 max-h-[80vh] overflow-y-auto">{body}</MenuContent>;
}

export function RowMenu({ children, items, disabled }: { children: ReactNode; items: ReactNode; disabled?: boolean }) {
  if (disabled) return <>{children}</>;
  return <ContextRoot content={(open) => <MenuContent>{open && items}</MenuContent>}>{children}</ContextRoot>;
}

// Mantém os diálogos montados ao fechar, sem criar consultas em cada linha da lista.
export function ContextRoot({ children, content, className = "contents", message }: {
  children: ReactNode;
  className?: string;
  content: (open: boolean, code?: string) => ReactNode;
  message?: boolean;
}) {
  const { t } = useTranslation();
  const [controller] = useState(() => createMenuController());
  const [code, setCode] = useState<string>();
  const [state, setState] = useState<"initial" | "open" | "closed">("initial");
  const open = state === "open";
  return (
    <Menu controller={controller} open={open} onOpenChange={(next) => {
      setState(next ? "open" : "closed");
      if (!next) setCode(undefined);
    }}>
      <MenuContextTrigger data-context-root="" className={className} aria-label={t("contextMenu.actions")}
        onKeyDownCapture={(event) => {
          if (event.key !== "ContextMenu" && !(event.shiftKey && event.key === "F10")) return;
          if (!(event.target instanceof HTMLElement) || event.defaultPrevented || event.target.closest("[data-context-root]") !== event.currentTarget) return;
          event.preventDefault();
          event.stopPropagation();
          void controller.open({ anchor: event.target });
        }}
        onContextMenuCapture={(event) => {
          if (!(event.target instanceof Element)) return;
          // Preserva o menu nativo nos campos e ao copiar uma seleção parcial.
          const selection = window.getSelection();
          if (event.target.closest("input,textarea,[contenteditable=true]") ||
              (selection && !selection.isCollapsed && selection.rangeCount > 0 && selection.getRangeAt(0).intersectsNode(event.target))) {
            event.stopPropagation();
            return;
          }
          if (message) setCode(event.target.closest("pre")?.textContent ?? undefined);
        }}>
        {children}
      </MenuContextTrigger>
      {state !== "initial" && content(open, code)}
    </Menu>
  );
}

// A consulta e o diálogo só existem nas linhas já abertas. Fechar o menu não perde a resposta.
function PluginContent({ source, open, children }: {
  source: NonNullable<ReturnType<typeof pluginTarget>>; open: boolean; children: ReactNode;
}) {
  const plugins = usePluginActions(source.context?.surface ?? "task", open, source.task, source.context);
  return <>
    <MenuContent className="min-w-44 max-h-[80vh] overflow-y-auto">
      {children}
      {open && plugins.items.length > 0 && <>
        <MenuSeparator />
        {plugins.items.map((item) => <MenuItem key={item.key} onSelect={() => plugins.run(item)}>{item.title}</MenuItem>)}
      </>}
    </MenuContent>
    {plugins.dialog}
  </>;
}
