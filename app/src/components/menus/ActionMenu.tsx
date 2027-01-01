import { Fragment, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { createMenuController, Menu, MenuContent, MenuContextTrigger, MenuItem, MenuSeparator } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import type { PluginMenuContext } from "@/api";
// As ações `context.*` se registram ao carregar o registro.
import "@/lib/context-menus/registry";
import type { MenuTarget } from "@/lib/context-menus/registry";
import { useTargetMenu } from "@/lib/actions";
import { PluginMenuItems } from "../PluginActions";
import i18n from "@/lib/i18n";

export async function copyText(text: string, success = "task.copied"): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    toast.success(i18n.t(success));
    return true;
  } catch (error) {
    toast.error(i18n.t("sidebar.copyError"), { description: String(error) });
    return false;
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
  const items = useTargetMenu(target);
  const danger = items.findIndex((item) => item.destructive);
  const additions = (Array.isArray(extra) ? extra.length > 0 : !!extra) && <><MenuSeparator />{extra}</>;
  return <>
    {items.map(({ id, group, disabled, destructive, confirm, def, title, run }, index) => {
      const Icon = def.icon;
      return <Fragment key={id}>
        {index === danger && additions}
        {index > 0 && (index === danger || group !== items[index - 1].group) && <MenuSeparator />}
        <MenuItem disabled={disabled} data-action-id={id}
          data-agent-confirm={confirm}
          className={destructive ? "text-failed" : undefined}
          onSelect={() => { run(); }}>
          {Icon && <Icon aria-hidden className="size-3.5" />}
          {def.label ?? t(title)}
        </MenuItem>
      </Fragment>;
    })}
    {danger < 0 && additions}
  </>;
}

/** Mantém o conteúdo fora do link ou botão. Só monta as opções ao abrir o menu. */
export function ActionMenu({ target, children, className = "contents", extra, inline }: {
  target: MenuTarget; children: ReactNode; className?: string; extra?: ReactNode; inline?: boolean;
}) {
  return <ContextRoot message={target.kind === "message"} className={className} inline={inline}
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
  return <MenuContent className="min-w-44 max-h-[80vh] overflow-y-auto">
    {body}
    {open && source && <PluginMenuItems source={source} separate />}
  </MenuContent>;
}

export function RowMenu({ children, items, disabled }: { children: ReactNode; items: ReactNode; disabled?: boolean }) {
  if (disabled) return <>{children}</>;
  return <ContextRoot content={(open) => <MenuContent>{open && items}</MenuContent>}>{children}</ContextRoot>;
}

// Mantém os diálogos montados ao fechar, sem criar consultas em cada linha da lista.
export function ContextRoot({ children, content, className = "contents", message, inline }: {
  children: ReactNode;
  className?: string;
  content: (open: boolean, code?: string) => ReactNode;
  message?: boolean;
  inline?: boolean;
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
      <MenuContextTrigger render={inline ? <span /> : undefined} data-context-root="" className={className} aria-label={t("contextMenu.actions")}
        onKeyDownCapture={(event) => {
          if (event.key !== "ContextMenu" && !(event.shiftKey && event.key === "F10")) return;
          if (!(event.target instanceof HTMLElement) || event.defaultPrevented || event.target.closest("[data-context-root]") !== event.currentTarget) return;
          event.preventDefault();
          event.stopPropagation();
          void controller.open({ anchor: event.target });
        }}
        onContextMenuCapture={(event) => {
          if (!(event.target instanceof Element)) return;
          // Preserva o menu nativo nos campos e numa seleção fora da conversa (nela, quem abre é o `SelectionActions`).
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
