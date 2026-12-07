/**
 * An empty environment variable (`FOO=` in a .env file or a CI secret that is
 * declared but blank) counts as unset, so the schema default or `optional()`
 * applies instead of failing validation on "". Takes the value rather than
 * the name: Next.js and Vite inline public variables only when they are
 * written as a literal `process.env.NAME` member access.
 */
export function unsetIfEmpty(value: string | undefined): string | undefined {
  return value === "" ? undefined : value;
}
