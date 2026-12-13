import { defineActions, runAction, type ActionContext } from "./actions";

type Options = { disabled?: boolean; confirm?: string };
type Invoke = () => unknown;
const owner = Symbol("action");

// Uma definição por operação, com a execução vinculada à instância da linha.
// O catálogo nunca retém a linha, o evento ou os dados de um formulário.
export function defineControl(name: string, title: string) {
  const id = "control." + name;
  type Binding = Options & { [owner]: string; invoke: Invoke };
  const binding = ({ payload }: ActionContext): Binding | undefined =>
    payload && typeof payload === "object" && owner in payload && payload[owner] === id
      ? payload as Binding : undefined;
  defineActions([{
    id, title, category: "view", contextual: true,
    visible: (ctx) => !!binding(ctx),
    enabled: (ctx) => !binding(ctx)?.disabled,
    confirm: (ctx) => binding(ctx)?.confirm,
    run: (ctx) => { binding(ctx)?.invoke(); },
  }]);

  function bind(invoke: Invoke, options: Options = {}) {
    const payload: Binding = { [owner]: id, invoke, ...options };
    const props = {
      "data-action-id": id,
      ...(options.disabled !== undefined && { disabled: options.disabled }),
      ...(options.confirm && { "data-agent-confirm": options.confirm }),
    };
    return {
      button: { ...props, onClick: () => { runAction(id, payload, "button"); } },
      item: { ...props, onSelect: () => { runAction(id, payload, "menu"); } },
      run: () => runAction(id, payload),
    };
  }
  return {
    bind,
    button: (run: Invoke, options?: Options) => bind(run, options).button,
    item: (run: Invoke, options?: Options) => bind(run, options).item,
    menu: <T,>(run: (value: T) => unknown) => ({
      "data-action-id": id,
      onAction: (value: T) => { runAction(id, { [owner]: id, invoke: () => run(value) }, "menu"); },
    }),
  };
}
