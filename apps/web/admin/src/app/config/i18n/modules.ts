/**
 * Feature modules that ship their own translation catalogs
 * (`src/modules/<module>/i18n/<locale>.json`), derived from the module
 * manifests via the registry. The type-level mirror is `messages.d.ts`.
 */
export { i18nNamespaces as i18nModules } from "@/app/config/modules/registry";
