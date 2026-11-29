import { describe, expect, it } from "vitest";

import {
  parseCreatePayload,
  parseUpdatePayload,
} from "@/modules/tasks/lib/task-writes";
import { TaskPriority } from "@/shared/api/connect/generated/aedst/tasks/v1/tasks_pb";

const create = {
  title: "Pay rent",
  description: "",
  priority: TaskPriority.HIGH,
  dueDate: "2026-12-01",
};

describe("queued task payloads", () => {
  it("parses a stored create back into the generated enum type", () => {
    const parsed = parseCreatePayload(JSON.stringify(create));

    expect(parsed).toEqual(create);
    // Typed as TaskPriority, so no cast is needed to index enum-keyed maps.
    expect(parsed?.priority).toBe(TaskPriority.HIGH);
  });

  it.each([
    ["UNSPECIFIED", TaskPriority.UNSPECIFIED],
    ["an unknown number", 99],
    ["a string", "HIGH"],
  ])("drops a create whose priority is %s", (_label, priority) => {
    expect(
      parseCreatePayload(JSON.stringify({ ...create, priority })),
    ).toBeUndefined();
  });

  it("requires the task id on an update", () => {
    expect(parseUpdatePayload(JSON.stringify(create))).toBeUndefined();
    expect(
      parseUpdatePayload(JSON.stringify({ ...create, taskId: "t-1" })),
    ).toEqual({ ...create, taskId: "t-1" });
  });

  it("drops malformed JSON", () => {
    expect(parseCreatePayload("{not json")).toBeUndefined();
  });
});
