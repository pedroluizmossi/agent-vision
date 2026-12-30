import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Maximize2Icon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle } from "@ui-sdk/react/dialog";

/** Um desenho da aba Comunicação com o botão que o abre em tela grande. `children` desenha nas duas formas. */
export function CommsExpand({ title, children }: { title: string; children: (expanded: boolean) => ReactNode }) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  return (
    <div className="flex flex-col gap-2">
      {children(false)}
      <Button className="self-end text-xs" onClick={() => setExpanded(true)}>
        <Maximize2Icon aria-hidden className="size-3.5" /> {t("comms.lanes.expand")}
      </Button>
      <Dialog open={expanded} onOpenChange={setExpanded}>
        <DialogBackdrop />
        <DialogContent className="flex h-[min(60rem,calc(100dvh-2rem))] w-[min(90rem,calc(100vw-2rem))] max-w-none flex-col gap-3 overflow-hidden p-4">
          <div className="flex items-center justify-between gap-2">
            <DialogTitle className="text-base">{title}</DialogTitle>
            <DialogClose aria-label={t("comms.lanes.close")} className="border-transparent bg-transparent px-2 shadow-none">
              <XIcon aria-hidden className="size-4" />
            </DialogClose>
          </div>
          {children(true)}
        </DialogContent>
      </Dialog>
    </div>
  );
}
