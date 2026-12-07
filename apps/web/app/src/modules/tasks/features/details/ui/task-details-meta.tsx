"use client";

import { timestampDate } from "@bufbuild/protobuf/wkt";
import { useLocale, useTranslations } from "next-intl";

import type { Task } from "@/shared/api/connect/generated/aedst/tasks/v1/tasks_pb";
import { formatDate, formatDateTime } from "@/shared/date/format-date";

/** Due date, author and timestamps of a task, as a description list. */
export function TaskDetailsMeta({ task }: { task: Task }) {
  const t = useTranslations("tasks.details");
  const locale = useLocale();
  return (
    <dl className="grid grid-cols-2 gap-x-4 gap-y-2 text-sm">
      <dt className="text-muted-foreground">{t("dueDate")}</dt>
      <dd>
        {task.dueDate
          ? formatDate(timestampDate(task.dueDate), locale)
          : t("noDueDate")}
      </dd>
      <dt className="text-muted-foreground">{t("createdBy")}</dt>
      <dd>{t("you")}</dd>
      <dt className="text-muted-foreground">{t("createdAt")}</dt>
      <dd>
        {task.createdAt
          ? formatDateTime(timestampDate(task.createdAt), locale)
          : "—"}
      </dd>
      <dt className="text-muted-foreground">{t("updatedAt")}</dt>
      <dd>
        {task.updatedAt
          ? formatDateTime(timestampDate(task.updatedAt), locale)
          : "—"}
      </dd>
    </dl>
  );
}
