import { lazy, Suspense, useState } from "react";
import { useTranslation } from "react-i18next";
import { Dialog, DialogBackdrop, DialogContent, DialogTitle, DialogTrigger } from "@ui-sdk/react/dialog";
import { BookOpen } from "lucide-react";
import { useDialogAction } from "@/lib/actions";
import { docForRoute, isDocTopic, panelDocs, type DocTopic } from "@/lib/documentation";

const DocsLibrary = lazy(() => import("../docs/DocsLibrary"));

export function DocsDialog({ pathname, maximized, trigger }: {
  pathname: string;
  maximized: string | null;
  /** O botão no cabeçalho; com as faixas, ele fica no pé da direita (`Stripe`) e abre pela ação `help.docs`. */
  trigger: boolean;
}) {
  const { t } = useTranslation();
  const [topic, setTopic] = useState<DocTopic | null>(null);
  const [expanded, setExpanded] = useState(false);
  const contextual = (maximized && panelDocs[maximized]) || docForRoute(pathname);
  useDialogAction("help.docs", (target) => setTopic(isDocTopic(target) ? target : contextual));
  return (
    <Dialog open={topic !== null} onOpenChange={(open) => {
      setTopic(open ? contextual : null);
      if (!open) setExpanded(false);
    }}>
      {trigger && <DialogTrigger aria-label={t("docs.title")} title={t("docs.title")} className="text-muted-fg border-transparent bg-transparent px-2 shadow-none">
        <BookOpen aria-hidden className="size-4" />
      </DialogTrigger>}
      <DialogBackdrop />
      <DialogContent data-expanded={expanded}
        className="h-[min(56rem,95dvh)] min-h-[min(26rem,95dvh)] w-[min(84rem,96vw)] min-w-[min(24rem,96vw)] max-w-[96vw] resize gap-0 overflow-hidden p-0 data-[expanded=true]:min-h-dvh data-[expanded=true]:min-w-screen data-[expanded=true]:resize-none data-[expanded=true]:rounded-none">
        {topic && (
          <Suspense fallback={<DialogTitle className="p-4">{t("docs.title")}</DialogTitle>}>
            <DocsLibrary initial={topic} expanded={expanded} onExpand={() => setExpanded(!expanded)} />
          </Suspense>
        )}
      </DialogContent>
    </Dialog>
  );
}
