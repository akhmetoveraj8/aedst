// Site-wide Lighthouse scan (Unlighthouse): crawls every route a project
// serves (sitemap + links) and fails when any page drops under the budget.
// It complements, never replaces, each project's lighthouserc.json: Lighthouse
// CI holds the strict per-URL budgets (Core Web Vitals, weight, requests) on a
// few pages; this catches the page nobody listed there.
//
//   pnpm lighthouse:site --site http://127.0.0.1:3100   (a running build)
//
// No browser is downloaded (the puppeteer build is denied in
// pnpm-workspace.yaml): it uses the system Chrome, or CHROME_PATH, for example
// the Chromium that `pnpm exec playwright install chromium` put on disk.
import { defineUnlighthouseConfig } from "unlighthouse/config";

const chromePath = process.env["CHROME_PATH"];

export default defineUnlighthouseConfig({
  outputPath: ".unlighthouse",
  chrome: { useSystem: true, useDownloadFallback: false },
  ...(chromePath ? { puppeteerOptions: { executablePath: chromePath } } : {}),
  scanner: {
    device: "mobile",
    // Local builds run unthrottled by default; a scan must match real phones.
    throttle: true,
    samples: 1,
    maxRoutes: 200,
    // One page per dynamic route is enough: /en/blog/a and /en/blog/b share code.
    dynamicSampling: 3,
  },
  ci: {
    // Lower than lighthouserc.json on purpose: a whole-site floor, not a target.
    budget: {
      performance: 90,
      accessibility: 100,
      "best-practices": 95,
      seo: 95,
    },
    reporter: "jsonExpanded",
    buildStatic: false,
  },
});
