import type * as React from "react";

/** CSS custom properties (`--name`) for an element's `style`. */
type CssVariables = Readonly<Record<`--${string}`, string | number>>;

/**
 * Types an inline `style` of CSS custom properties without a cast: React's
 * `CSSProperties` lists only standard properties, so an object literal with
 * `--name` keys fails its excess-property check, while a value of this type
 * is assignable as is.
 */
export function cssVariables(variables: CssVariables): React.CSSProperties {
  return variables;
}
