"use client";

import { useTranslations } from "next-intl";

import { TaskListRow } from "@/modules/tasks/features/list/ui/task-list-row";
import type { ListTasksResponse } from "@/shared/api/connect/generated/aedst/tasks/v1/tasks_pb";
import { Link } from "@/shared/i18n/navigation";
import { Button, buttonVariants } from "@/shared/ui/button";
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyTitle,
} from "@/shared/ui/empty";
import { LoadingSkeleton } from "@/shared/ui/loading-skeleton";
import { Skeleton } from "@/shared/ui/skeleton";

/** The body of the task list: loading, error, empty (with or without filters) or the rows. */
export function TaskListResults({
  data,
  isLoading,
  isError,
  hasFilters,
  onRetry,
}: {
  data: ListTasksResponse | undefined;
  isLoading: boolean;
  isError: boolean;
  hasFilters: boolean;
  onRetry: () => void;
}) {
  const t = useTranslations("tasks.list");

  if (isLoading) {
    return (
      <LoadingSkeleton className="flex flex-col gap-2">
        {[0, 1, 2].map((i) => (
          <Skeleton key={i} className="h-16 w-full" />
        ))}
      </LoadingSkeleton>
    );
  }
  if (isError) {
    return (
      <Empty role="alert">
        <EmptyHeader>
          <EmptyTitle>{t("errorTitle")}</EmptyTitle>
        </EmptyHeader>
        <EmptyContent>
          <Button variant="outline" onClick={onRetry}>
            {t("retry")}
          </Button>
        </EmptyContent>
      </Empty>
    );
  }
  if (data?.tasks.length === 0) {
    return (
      <Empty>
        <EmptyHeader>
          <EmptyTitle>
            {hasFilters ? t("noResultsTitle") : t("emptyTitle")}
          </EmptyTitle>
          <EmptyDescription>
            {hasFilters ? t("noResultsDescription") : t("emptyDescription")}
          </EmptyDescription>
        </EmptyHeader>
        {!hasFilters && (
          <EmptyContent>
            <Link href="/tasks/new" className={buttonVariants()}>
              {t("newTask")}
            </Link>
          </EmptyContent>
        )}
      </Empty>
    );
  }
  return (
    <ul className="flex flex-col gap-2">
      {data?.tasks.map((task) => (
        <TaskListRow key={task.id} task={task} />
      ))}
    </ul>
  );
}
