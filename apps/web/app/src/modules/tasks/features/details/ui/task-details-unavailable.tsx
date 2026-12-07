"use client";

import { useTranslations } from "next-intl";

import { Button } from "@/shared/ui/button";
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyTitle,
} from "@/shared/ui/empty";

/**
 * A task that cannot be shown: missing (or someone else's), or a load failure
 * the user can retry. The two get different messages.
 */
export function TaskDetailsUnavailable({
  isMissing,
  onRetry,
}: {
  isMissing: boolean;
  onRetry: () => void;
}) {
  const t = useTranslations("tasks.details");
  const tList = useTranslations("tasks.list");
  return (
    <Empty role={isMissing ? undefined : "alert"}>
      <EmptyHeader>
        <EmptyTitle>
          {isMissing ? t("notFoundTitle") : t("loadErrorTitle")}
        </EmptyTitle>
        {isMissing && (
          <EmptyDescription>{t("notFoundDescription")}</EmptyDescription>
        )}
      </EmptyHeader>
      {!isMissing && (
        <EmptyContent>
          <Button variant="outline" onClick={onRetry}>
            {tList("retry")}
          </Button>
        </EmptyContent>
      )}
    </Empty>
  );
}
