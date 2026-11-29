import { timestampFromDate } from "@bufbuild/protobuf/wkt";
import type { Client } from "@connectrpc/connect";

import { isSettablePriority } from "@/modules/tasks/lib/labels";
import type { TasksService } from "@/shared/api/connect/client";
import type {
  CreateTaskRequest,
  UpdateTaskRequest,
} from "@/shared/api/connect/generated/aedst/tasks/v1/tasks_pb";
import { parseDateInputValue } from "@/shared/date/format-date";

/**
 * The task writes that can be queued offline. Payloads are plain JSON of the
 * user's own form input - no tokens, no identity (they sit unencrypted in
 * IndexedDB until delivered).
 *
 * The fields are the generated request message's own (`CreateTaskRequest`,
 * so `priority` is the `TaskPriority` enum and a proto change breaks this
 * type, not a runtime call). The one exception is the due date: a protobuf
 * `Timestamp` is not JSON, so the queue keeps the date input's value.
 */
export type TaskCreatePayload = Pick<
  CreateTaskRequest,
  "title" | "description" | "priority"
> & {
  /** `yyyy-mm-dd` from the date input, or absent. */
  dueDate?: string | undefined;
};

export type TaskUpdatePayload = TaskCreatePayload & {
  taskId: UpdateTaskRequest["id"];
};

type TasksClient = Client<typeof TasksService>;

/** The header apps/server de-duplicates on (the outbox item id). */
function idempotent(idempotencyKey: string) {
  return { headers: { "Idempotency-Key": idempotencyKey } };
}

function due(payload: TaskCreatePayload) {
  return payload.dueDate
    ? timestampFromDate(parseDateInputValue(payload.dueDate))
    : undefined;
}

export function sendTaskCreate(
  client: TasksClient,
  idempotencyKey: string,
  payload: TaskCreatePayload,
) {
  return client.createTask(
    {
      title: payload.title,
      description: payload.description,
      priority: payload.priority,
      dueDate: due(payload),
    },
    idempotent(idempotencyKey),
  );
}

export function sendTaskUpdate(
  client: TasksClient,
  idempotencyKey: string,
  payload: TaskUpdatePayload,
) {
  return client.updateTask(
    {
      id: payload.taskId,
      title: payload.title,
      description: payload.description,
      priority: payload.priority,
      dueDate: due(payload),
      updateMask: {
        paths: ["title", "description", "priority", "due_date"],
      },
    },
    idempotent(idempotencyKey),
  );
}

function parseRecord(raw: string): Record<string, unknown> | undefined {
  try {
    const value: unknown = JSON.parse(raw);
    return typeof value === "object" && value !== null
      ? (value as Record<string, unknown>)
      : undefined;
  } catch {
    return undefined;
  }
}

function toCreate(
  value: Record<string, unknown>,
): TaskCreatePayload | undefined {
  const { title, description, priority, dueDate } = value;
  return typeof title === "string" &&
    typeof description === "string" &&
    isSettablePriority(priority) &&
    (dueDate === undefined || typeof dueDate === "string")
    ? {
        title,
        description,
        priority,
        ...(dueDate === undefined ? {} : { dueDate }),
      }
    : undefined;
}

/** Parses a queued create payload; `undefined` when malformed. */
export function parseCreatePayload(raw: string): TaskCreatePayload | undefined {
  const value = parseRecord(raw);
  return value && toCreate(value);
}

export function parseUpdatePayload(raw: string): TaskUpdatePayload | undefined {
  const value = parseRecord(raw);
  const base = value && toCreate(value);
  const taskId = value?.["taskId"];
  return base && typeof taskId === "string" ? { ...base, taskId } : undefined;
}
