import { render, screen } from "@testing-library/react";
import type { ReactElement } from "react";
import { describe, expect, it } from "vitest";

import { HighlightedText } from "@/modules/search/ui/highlighted-text";

// apps/server wraps matched terms in these Private Use Area characters.
const START = "";
const END = "";

/** Renders inside a wrapper so the assertions see only the snippet's nodes. */
function renderSnippet(ui: ReactElement) {
  render(<p data-testid="snippet">{ui}</p>);
}

describe("HighlightedText", () => {
  it("wraps matched terms in <mark> and leaves the rest as plain text", () => {
    renderSnippet(<HighlightedText text={`Fix the ${START}login${END} bug`} />);
    const snippet = screen.getByTestId("snippet");

    const marks = snippet.querySelectorAll("mark");
    expect(marks).toHaveLength(1);
    expect(marks[0]).toHaveTextContent("login");
    expect(snippet).toHaveTextContent("Fix the login bug");
  });

  it("marks every match", () => {
    render(<HighlightedText text={`${START}a${END} b ${START}c${END}`} />);

    expect(screen.getAllByText(/^[ac]$/).map((node) => node.tagName)).toEqual([
      "MARK",
      "MARK",
    ]);
  });

  it("renders plain text without any marker untouched", () => {
    renderSnippet(<HighlightedText text="Nothing to see" />);
    const snippet = screen.getByTestId("snippet");

    expect(snippet.querySelector("mark")).toBeNull();
    expect(snippet).toHaveTextContent("Nothing to see");
  });

  it("never interprets HTML in a snippet: it stays text", () => {
    renderSnippet(
      <HighlightedText text={`<img src=x onerror=alert(1)> ${START}x${END}`} />,
    );
    const snippet = screen.getByTestId("snippet");

    expect(snippet.querySelector("img")).toBeNull();
    expect(snippet).toHaveTextContent("<img src=x onerror=alert(1)> x");
  });

  it("drops an unbalanced marker instead of rendering it", () => {
    renderSnippet(<HighlightedText text={`broken ${START}run`} />);
    const snippet = screen.getByTestId("snippet");

    expect(snippet.querySelector("mark")).toBeNull();
    expect(snippet).toHaveTextContent("broken run");
  });
});
