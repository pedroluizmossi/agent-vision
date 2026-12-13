import { memo, type ReactNode } from "react";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { defineControl } from "@/lib/control-actions";

const selectAction = defineControl("promptMenu.select", "contextMenu.actions");


export const PromptMenu = memo(function PromptMenu({ prompts, icon, label, className, onPick }: {
  prompts: string[];
  icon: ReactNode;
  label: string;
  className: string;
  onPick: (text: string, index: number) => void;
}) {
  if (prompts.length === 0) return null;
  return (
    <Menu {...selectAction.menu((value) => {
      const index = Number(value);
      const chosen = prompts[index];
      if (chosen != null) onPick(chosen, index);
    })}>
      <MenuTrigger className={className}>
        {icon} {label}
      </MenuTrigger>
      <MenuContent className="max-w-[min(36rem,90vw)]">
        {prompts.map((text, i) => (
          <MenuItem key={text} value={String(i)} className="block max-w-full truncate">
            {text.split("\n", 1)[0]}
          </MenuItem>
        ))}
      </MenuContent>
    </Menu>
  );
});
