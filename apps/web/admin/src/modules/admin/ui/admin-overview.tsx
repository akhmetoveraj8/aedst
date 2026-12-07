"use client";

import { useQuery } from "@connectrpc/connect-query";
import { useLocale, useTranslations } from "use-intl";

import { AdminService } from "@/shared/api/connect/client";
import type { Locale } from "@/shared/i18n/locales";
import { formatBytes, formatNumber } from "@/shared/intl/format";
import { Button } from "@/shared/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/shared/ui/card";
import { Skeleton } from "@/shared/ui/skeleton";

const METRICS = [
  "tasksTotal",
  "tasksDone",
  "tasksOverdue",
  "mediaTotal",
  "mediaBytes",
  "pushDevices",
  "outboxLagSeconds",
  "jobsPending",
] as const;

function formatMetric(
  metric: (typeof METRICS)[number],
  value: number | bigint,
  locale: Locale,
): string {
  return metric === "mediaBytes"
    ? formatBytes(Number(value), locale)
    : formatNumber(value, locale);
}

/** Operator dashboard: counts and the two health signals (outbox lag, job backlog). */
export function AdminOverview() {
  const t = useTranslations("admin.overview");
  const locale = useLocale();
  const overview = useQuery(
    AdminService.method.getOverview,
    {},
    { refetchInterval: 30_000, meta: { feature: "admin" } },
  );

  if (overview.isError) {
    return (
      <div role="alert" className="flex items-center gap-3">
        <p>{t("loadError")}</p>
        <Button variant="outline" onClick={() => overview.refetch()}>
          {t("retry")}
        </Button>
      </div>
    );
  }

  return (
    <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
      {METRICS.map((metric) => {
        const value = overview.data?.[metric];
        return (
          <Card key={metric} role="group" aria-label={t(`metrics.${metric}`)}>
            <CardHeader>
              <CardTitle className="text-sm font-normal text-muted-foreground">
                <span>{t(`metrics.${metric}`)}</span>
              </CardTitle>
            </CardHeader>
            <CardContent>
              <p className="text-2xl font-semibold tabular-nums">
                {value === undefined ? (
                  <Skeleton className="h-8 w-16" />
                ) : (
                  formatMetric(metric, value, locale)
                )}
              </p>
            </CardContent>
          </Card>
        );
      })}
    </div>
  );
}
