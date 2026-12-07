"use client";

import { timestampDate } from "@bufbuild/protobuf/wkt";
import { useQuery } from "@connectrpc/connect-query";
import { keepPreviousData } from "@tanstack/react-query";
import { lazy, Suspense, useId, useMemo, useState } from "react";
import { useLocale, useTranslations } from "use-intl";

import { useCursorPages } from "@/modules/admin/lib/use-cursor-pages";
import { type AdminColumn, DataTable } from "@/modules/admin/ui/data-table";
import { AdminService } from "@/shared/api/connect/client";
import type { AdminTask } from "@/shared/api/connect/generated/aedst/admin/v1/admin_pb";
import { TaskStatus } from "@/shared/api/connect/generated/aedst/tasks/v1/tasks_pb";
import { formatDate, useDateLocale } from "@/shared/date/format-date";
import type { Locale } from "@/shared/i18n/locales";
import { useDebouncedValue } from "@/shared/lib/hooks/use-debounced-value";
import { Button } from "@/shared/ui/button";
import { Field, FieldLabel } from "@/shared/ui/field";
import { Input } from "@/shared/ui/input";

const PAGE_SIZE = 25;

// The dialog (Dialog stack, React Hook Form, Protovalidate) is needed only after
// "Delete" is clicked, so it loads on demand and then stays mounted.
const AdminDeleteTaskDialog = lazy(() =>
  import("@/modules/admin/ui/admin-delete-task-dialog").then((m) => ({
    default: m.AdminDeleteTaskDialog,
  })),
);

const STATUS_KEYS: Partial<Record<number, "todo" | "inProgress" | "done">> = {
  [TaskStatus.TODO]: "todo",
  [TaskStatus.IN_PROGRESS]: "inProgress",
  [TaskStatus.DONE]: "done",
};

type TasksT = ReturnType<typeof useTranslations<"admin.tasks">>;

/**
 * Column definitions live outside the component so their cell renderers are
 * not re-created as new component types on every render.
 */
function taskColumns(
  t: TasksT,
  locale: Locale,
  onDelete: (task: AdminTask) => void,
): Array<AdminColumn<AdminTask>> {
  return [
    { accessorKey: "title", header: t("taskTitle") },
    {
      id: "owner",
      header: t("owner"),
      cell: ({ row }) => (
        <code className="text-xs">{row.original.ownerId.slice(0, 8)}</code>
      ),
    },
    {
      id: "status",
      header: t("status"),
      cell: ({ row }) => {
        const key = STATUS_KEYS[row.original.status];
        return key ? t(`statuses.${key}`) : "—";
      },
    },
    {
      id: "createdAt",
      header: t("createdAt"),
      cell: ({ row }) =>
        row.original.createdAt
          ? formatDate(timestampDate(row.original.createdAt), locale)
          : "—",
    },
    {
      id: "actions",
      header: () => <span className="sr-only">{t("actions")}</span>,
      cell: ({ row }) => (
        <Button
          variant="destructive"
          size="sm"
          onClick={() => onDelete(row.original)}
        >
          {t("delete")}
        </Button>
      ),
    },
  ];
}

/** Every user's tasks (cross-tenant read) with delete-with-reason (audited). */
export function AdminTasks() {
  const t = useTranslations("admin.tasks");
  const locale = useLocale();
  useDateLocale(locale);
  const searchId = useId();
  const pages = useCursorPages();
  const query = useDebouncedValue(pages.query.trim(), 300);
  const [deleting, setDeleting] = useState<{
    task: AdminTask;
    open: boolean;
  } | null>(null);

  const tasks = useQuery(
    AdminService.method.listTasks,
    { query, pageSize: PAGE_SIZE, pageToken: pages.pageToken },
    { placeholderData: keepPreviousData, meta: { feature: "admin" } },
  );

  const columns = useMemo(
    () => taskColumns(t, locale, (task) => setDeleting({ task, open: true })),
    [t, locale],
  );

  return (
    <div className="flex flex-col gap-3">
      <Field className="max-w-sm">
        <FieldLabel htmlFor={searchId}>{t("search")}</FieldLabel>
        <Input
          id={searchId}
          type="search"
          value={pages.query}
          onChange={(event) => pages.setQuery(event.target.value)}
        />
      </Field>
      <DataTable
        label={t("title")}
        columns={columns}
        data={tasks.data?.tasks}
        isLoading={tasks.isFetching}
        emptyText={tasks.isError ? t("loadError") : t("empty")}
        hasPrevious={pages.hasPrevious}
        hasNext={Boolean(tasks.data?.nextPageToken)}
        onPrevious={pages.previous}
        onNext={() => pages.next(tasks.data?.nextPageToken ?? "")}
      />
      {deleting && (
        <Suspense fallback={null}>
          <AdminDeleteTaskDialog
            task={deleting.task}
            open={deleting.open}
            onClose={() => setDeleting({ ...deleting, open: false })}
          />
        </Suspense>
      )}
    </div>
  );
}
