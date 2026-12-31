// Os avisos do app (`toast`), no canto de cima. O que vem de `lib/notify.ts` tem o cartão dele; nos outros, o botão só aparece com uma ação.
import { useTranslation } from "react-i18next";
import { Toast, ToastAction, ToastClose, ToastDescription, ToastRegion, ToastTitle } from "@ui-sdk/react/toast";
import { XIcon } from "lucide-react";
import { NoticeCard } from "@/components/NoticeCard";
import { isNotice } from "@/lib/notice";

export function Notifications() {
  const { t } = useTranslation();
  const close = (
    <ToastClose aria-label={t("toast.close")}>
      <XIcon className="size-4" aria-hidden="true" />
    </ToastClose>
  );
  return (
    <ToastRegion side="top" align="end" aria-label={t("toast.region")}>
      {(toast) => isNotice(toast.data) ? <NoticeCard notice={toast.data} close={close} /> : (
        <Toast>
          <ToastTitle />
          <ToastDescription />
          {toast.action && <ToastAction data-variant="solid" className="order-last" />}
          {close}
        </Toast>
      )}
    </ToastRegion>
  );
}
