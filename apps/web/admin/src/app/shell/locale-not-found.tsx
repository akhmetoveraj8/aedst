import { useTranslations } from "use-intl";

import { Link } from "@/shared/i18n/navigation";
import { PageMain } from "@/shared/lib/layout/page-main";
import { buttonVariants } from "@/shared/ui/button";

export function LocaleNotFound() {
  const t = useTranslations("common");

  return (
    <PageMain className="items-center justify-center gap-4 px-4 py-24 text-center">
      <title>{t("errors.notFoundTitle")}</title>
      <p className="text-sm font-medium text-muted-foreground">404</p>
      <h1 className="text-2xl font-semibold text-foreground">
        {t("errors.notFoundTitle")}
      </h1>
      <p className="max-w-md text-sm text-muted-foreground">
        {t("errors.notFoundDescription")}
      </p>
      <Link href="/" className={buttonVariants()}>
        {t("actions.goHome")}
      </Link>
    </PageMain>
  );
}
