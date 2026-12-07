import type { ReactNode } from "react";

/**
 * Whether an optional slot (`title`, `description`, `icon`...) renders
 * anything, so its wrapper element is only emitted when it does. Explicit
 * instead of a truthiness check: `0` is content (React renders "0"), while
 * `null`, `undefined`, booleans and "" render nothing.
 */
export function hasContent(node: ReactNode): boolean {
  return (
    node !== null &&
    node !== undefined &&
    typeof node !== "boolean" &&
    node !== ""
  );
}
