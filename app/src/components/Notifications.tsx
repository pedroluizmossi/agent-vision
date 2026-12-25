// Os avisos do app (`toast`), no canto de cima. O botão só aparece no aviso que tem uma ação.
import { useTranslation } from "react-i18next";
import { Toast, ToastAction, ToastClose, ToastDescription, ToastRegion, ToastTitle } from "@ui-sdk/react/toast";
import { XIcon } from "lucide-react";

export function Notifications() {
  const { t } = useTranslation();
  return (
    <ToastRegion side="top" align="end" aria-label={t("toast.region")}>
      {(toast) => (
        <Toast>
          <ToastTitle />
          <ToastDescription />
          {toast.action && <ToastAction data-variant="solid" className="order-last" />}
          <ToastClose aria-label={t("toast.close")}>
            <XIcon className="size-4" aria-hidden="true" />
          </ToastClose>
        </Toast>
      )}
    </ToastRegion>
  );
}
