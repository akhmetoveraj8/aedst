import type { Decorator, Preview } from "@storybook/nextjs-vite";
import { NextIntlClientProvider } from "next-intl";
import { type ReactNode, useEffect } from "react";

import { DirectionProvider } from "@/shared/ui/direction";
import { TooltipProvider } from "@/shared/ui/tooltip";
import commonMessages from "@i18n/common/en.json";

import "../src/app/styles/globals.css";

type Theme = "light" | "dark";
type Direction = "ltr" | "rtl";

/**
 * Toolbar-driven theme (`.dark` class, the same switch next-themes uses) and
 * text direction (`dir` on <html> plus Base UI's DirectionProvider, as in the
 * app's locale layout), so every story can be checked in light/dark and RTL.
 */
function ThemeAndDirection({
  theme,
  direction,
  children,
}: {
  theme: Theme;
  direction: Direction;
  children: ReactNode;
}) {
  useEffect(() => {
    const root = document.documentElement;
    root.classList.toggle("dark", theme === "dark");
    root.style.colorScheme = theme;
    root.dir = direction;
  }, [theme, direction]);

  return (
    <NextIntlClientProvider locale="en" messages={{ common: commonMessages }}>
      <DirectionProvider direction={direction}>
        <TooltipProvider>
          <div className="bg-background p-6 font-sans text-foreground">
            {children}
          </div>
        </TooltipProvider>
      </DirectionProvider>
    </NextIntlClientProvider>
  );
}

// The toolbars below offer exactly these values; anything else is the default.
const withThemeAndDirection: Decorator = (Story, context) => (
  <ThemeAndDirection
    theme={context.globals["theme"] === "dark" ? "dark" : "light"}
    direction={context.globals["direction"] === "rtl" ? "rtl" : "ltr"}
  >
    <Story />
  </ThemeAndDirection>
);

const preview: Preview = {
  decorators: [withThemeAndDirection],
  globalTypes: {
    theme: {
      description: "Color theme",
      toolbar: {
        title: "Theme",
        icon: "circlehollow",
        items: [
          { value: "light", title: "Light", icon: "sun" },
          { value: "dark", title: "Dark", icon: "moon" },
        ],
        dynamicTitle: true,
      },
    },
    direction: {
      description: "Text direction",
      toolbar: {
        title: "Direction",
        icon: "transfer",
        items: [
          { value: "ltr", title: "LTR" },
          { value: "rtl", title: "RTL" },
        ],
        dynamicTitle: true,
      },
    },
  },
  // `pnpm test:stories:rtl-dark` re-runs every story (and its axe check)
  // right-to-left in the dark theme; a story's own `globals` still win.
  initialGlobals: {
    theme: import.meta.env["STORYBOOK_THEME"] === "dark" ? "dark" : "light",
    direction: import.meta.env["STORYBOOK_DIRECTION"] === "rtl" ? "rtl" : "ltr",
  },
  parameters: {
    layout: "centered",
    controls: { expanded: true },
    // Accessibility violations fail the story test (`pnpm test:stories`).
    a11y: { test: "error" },
  },
};

export default preview;
