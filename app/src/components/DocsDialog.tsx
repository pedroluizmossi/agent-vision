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
  const contextual = (maximized && panelDocs[maximized]) || docForRoute(pathname);
  useDialogAction("help.docs", (target) => setTopic(isDocTopic(target) ? target : contextual));
  return (
    <Dialog open={topic !== null} onOpenChange={(open) => setTopic(open ? contextual : null)}>
      {trigger && <DialogTrigger aria-label={t("docs.title")} title={t("docs.title")} className="text-muted-fg border-transparent bg-transparent px-2 shadow-none">
        <BookOpen aria-hidden className="size-4" />
      </DialogTrigger>}
      <DialogBackdrop />
      <DialogContent className="h-[min(54rem,calc(100dvh-2rem))] min-h-[min(26rem,90dvh)] w-[min(76rem,calc(100vw-2rem))] min-w-[min(48rem,95vw)] max-w-[calc(100vw-1rem)] resize gap-0 overflow-hidden p-0">
        {topic && (
          <Suspense fallback={<DialogTitle className="p-4">{t("docs.title")}</DialogTitle>}>
            <DocsLibrary initial={topic} />
          </Suspense>
        )}
      </DialogContent>
    </Dialog>
  );
}
