import type { CSSProperties } from "react";

/**
 * What a box is. It only changes the colour (and the legend text), so a diagram reads at a glance.
 * Architecture kinds: unit, feature, store, external, process, group.
 * Technology-selection kinds (status words of docs/content/engineering/technology-selection.mdx):
 * adopted, optional, deferred, candidate, avoid; plus step and question for decision procedures.
 */
export type FlowKind =
  | "unit"
  | "feature"
  | "store"
  | "external"
  | "group"
  | "process"
  | "adopted"
  | "optional"
  | "deferred"
  | "candidate"
  | "avoid"
  | "step"
  | "question";

type KindStyle = { bg: string; border: string; label: string; dashed?: boolean; strike?: boolean };

const tint = (color: string, pct: number) => `color-mix(in oklab, ${color} ${pct}%, var(--color-fd-card))`;

// Docs-site colours: the design tokens cover the apps, not this site (check:colors scans apps/ only).
const GREEN = "#10b981";
const AMBER = "#f59e0b";
const VIOLET = "#8b5cf6";
const RED = "#ef4444";
const PRIMARY = "var(--color-fd-primary)";

export const KIND_STYLE: Record<FlowKind, KindStyle> = {
  unit: { bg: tint(PRIMARY, 12), border: PRIMARY, label: "Module or unit" },
  feature: { bg: tint(GREEN, 14), border: GREEN, label: "Feature" },
  store: { bg: tint(AMBER, 14), border: AMBER, label: "Data store" },
  external: { bg: "var(--color-fd-muted)", border: "var(--color-fd-border)", label: "Outside the system" },
  process: { bg: tint(VIOLET, 14), border: VIOLET, label: "Process" },
  group: { bg: "transparent", border: "var(--color-fd-border)", label: "Group", dashed: true },
  adopted: { bg: tint(GREEN, 16), border: GREEN, label: "Adopted: in the repo, use it" },
  optional: { bg: tint(PRIMARY, 14), border: PRIMARY, label: "Optional: in the repo, off until configured" },
  deferred: { bg: tint(AMBER, 16), border: AMBER, label: "Deferred: decided, no code until the trigger holds" },
  candidate: { bg: tint(VIOLET, 12), border: VIOLET, label: "Candidate: needs a decision row first", dashed: true },
  avoid: { bg: tint(RED, 10), border: RED, label: "Avoid: not chosen", strike: true },
  step: { bg: "var(--color-fd-card)", border: "var(--color-fd-foreground)", label: "Step" },
  question: { bg: tint(PRIMARY, 8), border: PRIMARY, label: "Question", dashed: true },
};

/** CSS variables that make React Flow follow the docs theme (light and dark). */
export const FLOW_VARS = {
  "--xy-edge-stroke-default": "var(--color-fd-muted-foreground)",
  "--xy-edge-stroke-selected-default": "var(--color-fd-foreground)",
  "--xy-background-color-default": "transparent",
  "--xy-attribution-background-color-default": "transparent",
  "--xy-node-border-radius-default": "8px",
  "--xy-controls-button-background-color-default": "var(--color-fd-card)",
  "--xy-controls-button-background-color-hover-default": "var(--color-fd-muted)",
  "--xy-controls-button-color-default": "var(--color-fd-foreground)",
  "--xy-controls-button-border-color-default": "var(--color-fd-border)",
  "--xy-minimap-background-color-default": "var(--color-fd-card)",
  "--xy-minimap-mask-background-color-default": "color-mix(in oklab, var(--color-fd-background) 70%, transparent)",
} as CSSProperties;
