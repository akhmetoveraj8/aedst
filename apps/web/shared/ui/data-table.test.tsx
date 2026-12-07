import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import {
  DataTable,
  type DataTableColumn,
  type DataTableProps,
} from "@/shared/ui/data-table";

type Row = { id: string; name: string; count: number };

// Module scope, as the component's contract demands: a new array per render
// would rebuild the row model.
const columns: Array<DataTableColumn<Row>> = [
  { accessorKey: "name", header: "Name" },
  { id: "count", header: "Count", cell: ({ row }) => `${row.original.count}x` },
];

const rows: Row[] = [
  { id: "1", name: "beta", count: 5 },
  { id: "2", name: "alpha", count: 2 },
];

function renderTable(props: Partial<DataTableProps<Row>> = {}) {
  return render(
    <DataTable<Row>
      label="Things"
      columns={columns}
      data={rows}
      emptyText="Nothing here."
      {...props}
    />,
  );
}

const cellTexts = () =>
  screen.getAllByRole("cell").map((cell) => cell.textContent);

describe("DataTable", () => {
  it("renders headers and one row per item, using custom cells", () => {
    renderTable();

    expect(screen.getByRole("table", { name: "Things" })).toBeInTheDocument();
    expect(screen.getByRole("cell", { name: "alpha" })).toBeInTheDocument();
    expect(screen.getByRole("cell", { name: "5x" })).toBeInTheDocument();
    expect(screen.getAllByRole("row")).toHaveLength(3); // header + 2
  });

  it("shows the empty text without data, and the loading text while loading", () => {
    const { rerender } = renderTable({ data: [] });
    expect(screen.getByText("Nothing here.")).toBeInTheDocument();

    rerender(
      <DataTable<Row>
        label="Things"
        columns={columns}
        data={undefined}
        emptyText="Nothing here."
        isLoading
        loadingText="Loading…"
      />,
    );
    expect(screen.getByText("Loading…")).toBeInTheDocument();
    expect(screen.queryByText("Nothing here.")).not.toBeInTheDocument();
    expect(screen.getByRole("table")).toHaveAttribute("aria-busy", "true");
  });

  it("sorts on the client by default, announced through aria-sort", async () => {
    const user = userEvent.setup();
    renderTable();

    const header = screen.getByRole("columnheader", { name: /Name/ });
    expect(header).toHaveAttribute("aria-sort", "none");
    await user.click(screen.getByRole("button", { name: /Name/ }));

    expect(header).toHaveAttribute("aria-sort", "ascending");
    expect(cellTexts()[0]).toBe("alpha");
  });

  it("keeps the server order when sortable is false", () => {
    renderTable({ sortable: false });

    expect(
      screen.queryByRole("button", { name: /Name/ }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("columnheader", { name: "Name" }),
    ).not.toHaveAttribute("aria-sort");
    expect(cellTexts()[0]).toBe("beta");
  });

  it("renders keyset pager controls that follow the flags and call back", async () => {
    const user = userEvent.setup();
    const onPrevious = vi.fn();
    const onNext = vi.fn();
    const pager = {
      label: "Pages",
      previousLabel: "Previous",
      nextLabel: "Next",
      hasPrevious: false,
      hasNext: true,
      onPrevious,
      onNext,
    };
    const { rerender } = renderTable({ pager });

    expect(screen.getByRole("navigation", { name: "Pages" })).toBeVisible();
    expect(screen.getByRole("button", { name: "Previous" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Next" }));
    expect(onNext).toHaveBeenCalledOnce();

    rerender(
      <DataTable<Row>
        label="Things"
        columns={columns}
        data={rows}
        emptyText="Nothing here."
        pager={{ ...pager, hasPrevious: true, hasNext: false }}
      />,
    );
    expect(screen.getByRole("button", { name: "Next" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Previous" }));
    expect(onPrevious).toHaveBeenCalledOnce();
  });
});
