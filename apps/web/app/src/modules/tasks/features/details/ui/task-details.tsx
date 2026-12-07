"use client";

import { timestampDate } from "@bufbuild/protobuf/wkt";
import { Code, ConnectError } from "@connectrpc/connect";
import { useMutation, useQuery } from "@connectrpc/connect-query";
import { useQueryClient } from "@tanstack/react-query";
import { useLocale, useTranslations } from "next-intl";
import dynamic from "next/dynamic";
import { useState } from "react";

import { TaskDetailsMeta } from "@/modules/tasks/features/details/ui/task-details-meta";
import { TaskDetailsUnavailable } from "@/modules/tasks/features/details/ui/task-details-unavailable";
import { ALL_PRIORITIES } from "@/modules/tasks/lib/labels";
import { tasksQueryKey } from "@/modules/tasks/lib/task-query-keys";
import {
  useQueuedTasks,
  useUpdateTask,
} from "@/modules/tasks/lib/use-task-writes";
import { PriorityBadge } from "@/modules/tasks/ui/priority-badge";
import { StatusBadge } from "@/modules/tasks/ui/status-badge";
import type {
  SettablePriority,
  TaskFormValues,
} from "@/modules/tasks/ui/task-form";
import { TasksService } from "@/shared/api/connect/client";
import {
  TaskPriority,
  TaskStatus,
} from "@/shared/api/connect/generated/aedst/tasks/v1/tasks_pb";
import { mutationKeyFor } from "@/shared/api/connect/mutation-key";
import { formatDateInputValue, useDateLocale } from "@/shared/date/format-date";
import { Link, useRouter } from "@/shared/i18n/navigation";
import { track } from "@/shared/lib/analytics/analytics";
import { errorMessageKey, toAppError } from "@/shared/lib/errors/app-error";
import { Badge } from "@/shared/ui/badge";
import { Button, buttonVariants } from "@/shared/ui/button";
import { LoadingSkeleton } from "@/shared/ui/loading-skeleton";
import { Skeleton } from "@/shared/ui/skeleton";

// The edit form (and the Select stack it needs) is only used after "Edit", so
// it stays out of the details route's first load.
const DeleteTaskDialog = dynamic(() =>
  import("@/modules/tasks/features/details/ui/delete-task-dialog").then(
    (m) => m.DeleteTaskDialog,
  ),
);

const TaskForm = dynamic(
  () => import("@/modules/tasks/ui/task-form").then((m) => m.TaskForm),
  { loading: () => <Skeleton className="h-64 w-full" /> },
);

function toDateInputValue(date: Date | undefined) {
  return date ? formatDateInputValue(date) : "";
}

/** UNSPECIFIED (never set by this client) edits as the create default. */
function editablePriority(priority: TaskPriority): SettablePriority {
  return ALL_PRIORITIES.find((p) => p === priority) ?? TaskPriority.MEDIUM;
}

export function TaskDetails({ taskId }: { taskId: string }) {
  const t = useTranslations("tasks.details");
  const tForm = useTranslations("tasks.form");
  const tSync = useTranslations("tasks.sync");
  const tErrors = useTranslations("common.errors");
  const locale = useLocale();
  useDateLocale(locale);
  const router = useRouter();
  const queryClient = useQueryClient();
  const [isEditing, setIsEditing] = useState(false);
  const [confirmingDelete, setConfirmingDelete] = useState(false);

  const { data, isLoading, isError, error, refetch } = useQuery(
    TasksService.method.getTask,
    { id: taskId },
  );

  // This task, the list and the dashboard stats can all change from any of
  // these actions, so every TasksService query is invalidated (not the whole
  // cache: other modules' data is unaffected; the outbox provider owns the
  // global refetch after a drain).
  function invalidateAll() {
    return queryClient.invalidateQueries({ queryKey: tasksQueryKey() });
  }

  // These mutations render their own inline error below, so they opt out of
  // the global error toast (`meta.silent`).
  const updateTask = useUpdateTask();
  const { updates } = useQueuedTasks();
  const syncStatus = updates.find((u) => u.payload.taskId === taskId)?.status;
  const completeTask = useMutation(TasksService.method.completeTask, {
    mutationKey: mutationKeyFor(TasksService.method.completeTask),
    meta: { silent: true, feature: "tasks" },
    onSuccess: () => {
      track("task_completed");
      return invalidateAll();
    },
  });
  const reopenTask = useMutation(TasksService.method.reopenTask, {
    mutationKey: mutationKeyFor(TasksService.method.reopenTask),
    meta: { silent: true, feature: "tasks" },
    onSuccess: invalidateAll,
  });
  const deleteTask = useMutation(TasksService.method.deleteTask, {
    mutationKey: mutationKeyFor(TasksService.method.deleteTask),
    meta: { silent: true, feature: "tasks" },
    onSuccess: () => {
      void invalidateAll();
      router.push("/tasks");
    },
  });

  if (isLoading) {
    return <LoadingSkeleton className="h-64 w-full max-w-lg" />;
  }

  // A missing/foreign task is a "not found"; anything else (network, server
  // error) is a load failure the user can retry — not the same message.
  const isMissing =
    !isError || (error instanceof ConnectError && error.code === Code.NotFound);

  if (isError || !data?.task) {
    return (
      <TaskDetailsUnavailable
        isMissing={isMissing}
        onRetry={() => void refetch()}
      />
    );
  }

  const task = data.task;
  // The server's text is diagnostic English: the user sees the translated
  // kind, and the mutation cache already sent the raw error to Sentry.
  const actionError = [
    updateTask.error,
    completeTask.error,
    reopenTask.error,
    deleteTask.error,
  ].find((candidate) => candidate !== null);

  if (isEditing) {
    return (
      <TaskForm
        mode="edit"
        defaultValues={{
          title: task.title,
          description: task.description,
          priority: editablePriority(task.priority),
          dueDate: toDateInputValue(
            task.dueDate ? timestampDate(task.dueDate) : undefined,
          ),
        }}
        isSubmitting={updateTask.isPending}
        onCancel={() => setIsEditing(false)}
        submitErrorKind={
          updateTask.error ? toAppError(updateTask.error).kind : undefined
        }
        onSubmit={(values: TaskFormValues) =>
          updateTask.mutate(
            {
              taskId: task.id,
              title: values.title,
              description: values.description,
              priority: values.priority,
              dueDate: values.dueDate || undefined,
            },
            { onSuccess: () => setIsEditing(false) },
          )
        }
      />
    );
  }

  return (
    <div className="flex max-w-lg flex-col gap-4">
      <Link
        href="/tasks"
        className={buttonVariants({ variant: "ghost", className: "w-fit" })}
      >
        {t("backToList")}
      </Link>

      <div className="flex items-start justify-between gap-3">
        <h1 className="text-xl font-semibold">{task.title}</h1>
        <div className="flex shrink-0 items-center gap-2">
          {syncStatus && (
            <Badge
              variant={syncStatus === "failed" ? "destructive" : "secondary"}
            >
              {syncStatus === "failed"
                ? tSync("failedBadge")
                : tSync("pendingBadge")}
            </Badge>
          )}
          <PriorityBadge priority={task.priority} />
          <StatusBadge status={task.status} />
        </div>
      </div>

      {task.description && (
        <p className="whitespace-pre-wrap text-muted-foreground">
          {task.description}
        </p>
      )}

      <TaskDetailsMeta task={task} />

      <div className="flex flex-wrap items-center gap-2">
        <Button variant="outline" onClick={() => setIsEditing(true)}>
          {t("edit")}
        </Button>

        {task.status === TaskStatus.DONE ? (
          <Button
            variant="outline"
            onClick={() => reopenTask.mutate({ id: task.id })}
            disabled={reopenTask.isPending}
          >
            {t("reopen")}
          </Button>
        ) : (
          <Button
            onClick={() => completeTask.mutate({ id: task.id })}
            disabled={completeTask.isPending}
          >
            {t("complete")}
          </Button>
        )}

        <Button variant="destructive" onClick={() => setConfirmingDelete(true)}>
          {t("delete")}
        </Button>
        {confirmingDelete && (
          <DeleteTaskDialog
            open
            onOpenChange={setConfirmingDelete}
            onConfirm={() => deleteTask.mutate({ id: task.id })}
          />
        )}
      </div>

      {actionError && (
        <p role="alert" className="text-sm text-destructive">
          {tForm("error", {
            message: tErrors(errorMessageKey(toAppError(actionError).kind)),
          })}
        </p>
      )}
    </div>
  );
}
