"use client";

import {
  ArrowDown01Icon,
  ArrowUp01Icon,
  ArrowUpDownIcon,
} from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  type ColumnDef,
  createSortedRowModel,
  type RowData,
  rowSortingFeature,
  sortFn_alphanumeric,
  sortFn_alphanumericCaseSensitive,
  sortFn_basic,
  sortFn_datetime,
  sortFn_text,
  sortFn_textCaseSensitive,
  tableFeatures,
  useTable,
} from "@tanstack/react-table";
import { cn } from "cn";

import { Button } from "@/shared/ui/button";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/shared/ui/table";

/** Client-side sorting only; filtering and fetching pages stay with the caller. */
const dataTableFeatures = tableFeatures({
  rowSortingFeature,
  sortedRowModel: createSortedRowModel(),
  // Every built-in, registered by name, so `sortFn: "auto"` and named sortFns
  // resolve exactly as with the deprecated all-in-one `sortFns` export.
  sortFns: {
    alphanumeric: sortFn_alphanumeric,
    alphanumericCaseSensitive: sortFn_alphanumericCaseSensitive,
    basic: sortFn_basic,
    datetime: sortFn_datetime,
    text: sortFn_text,
    textCaseSensitive: sortFn_textCaseSensitive,
  },
});

type DataTableColumn<TData extends RowData, TValue = unknown> = ColumnDef<
  typeof dataTableFeatures,
  TData,
  TValue
>;

const EMPTY: never[] = [];
const SORT_ICON = {
  asc: ArrowUp01Icon,
  desc: ArrowDown01Icon,
  none: ArrowUpDownIcon,
} as const;
const ARIA_SORT = {
  asc: "ascending",
  desc: "descending",
  none: "none",
} as const;

/**
 * Previous/next controls for keyset (cursor) paging, where the server returns
 * only a "next" token. The kit never hardcodes text: every label comes from
 * the caller's message catalogue.
 */
interface DataTablePager {
  /** Accessible name of the pagination landmark. */
  label: string;
  previousLabel: string;
  nextLabel: string;
  hasPrevious: boolean;
  hasNext: boolean;
  onPrevious: () => void;
  onNext: () => void;
}

interface DataTableProps<TData extends RowData> {
  /** Accessible name of the table and of its scrollable region. */
  label: string;
  /** Define at module scope or memoize: a new array rebuilds the row model. */
  columns: Array<DataTableColumn<TData>>;
  data: TData[] | undefined;
  /** Shown in the single body row while there are no rows. */
  emptyText: string;
  isLoading?: boolean;
  /** Replaces `emptyText` while `isLoading` and there are no rows. */
  loadingText?: string;
  /**
   * `false` for server-ordered rows (a page of a keyset list): sorting one
   * page on the client would misrepresent the order of the whole list.
   */
  sortable?: boolean;
  /** Renders previous/next controls under the table (see `DataTablePager`). */
  pager?: DataTablePager;
  className?: string;
}

/**
 * shadcn/ui data table: TanStack Table (headless) rendered with the kit's
 * `Table` primitives. Sortable columns get a header button and `aria-sort`;
 * set `enableSorting: false` on a column, or `sortable={false}` on the
 * table, to opt out. `pager` adds keyset previous/next controls.
 */
function DataTable<TData extends RowData>({
  label,
  columns,
  data,
  emptyText,
  isLoading = false,
  loadingText,
  sortable = true,
  pager,
  className,
}: DataTableProps<TData>) {
  const table = useTable({
    features: dataTableFeatures,
    columns,
    data: data ?? (EMPTY as TData[]),
    enableSorting: sortable,
  });
  const rows = table.getRowModel().rows;

  const region = (
    <section
      data-slot="data-table"
      aria-label={label}
      // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrollable region must be keyboard reachable
      tabIndex={0}
      className={cn(
        "overflow-x-auto rounded-md border outline-none focus-visible:ring-3 focus-visible:ring-ring",
        className,
      )}
    >
      <Table aria-label={label} aria-busy={isLoading}>
        <TableHeader>
          {table.getHeaderGroups().map((group) => (
            <TableRow key={group.id}>
              {group.headers.map((header) => {
                const canSort = header.column.getCanSort();
                const direction = header.column.getIsSorted();
                const sorted = direction === false ? "none" : direction;
                return (
                  <TableHead
                    key={header.id}
                    aria-sort={canSort ? ARIA_SORT[sorted] : undefined}
                  >
                    {!header.isPlaceholder && canSort ? (
                      <Button
                        variant="ghost"
                        size="sm"
                        className="-ms-2.5"
                        onClick={header.column.getToggleSortingHandler()}
                      >
                        <table.FlexRender header={header} />
                        <HugeiconsIcon
                          icon={SORT_ICON[sorted]}
                          strokeWidth={2}
                          data-icon="inline-end"
                          aria-hidden="true"
                        />
                      </Button>
                    ) : null}
                    {!header.isPlaceholder && !canSort ? (
                      <table.FlexRender header={header} />
                    ) : null}
                  </TableHead>
                );
              })}
            </TableRow>
          ))}
        </TableHeader>
        <TableBody>
          {rows.length === 0 ? (
            <TableRow>
              <TableCell
                colSpan={columns.length}
                className="h-20 text-center text-muted-foreground"
              >
                {isLoading && loadingText ? loadingText : emptyText}
              </TableCell>
            </TableRow>
          ) : (
            rows.map((row) => (
              <TableRow key={row.id}>
                {row.getAllCells().map((cell) => (
                  <TableCell key={cell.id}>
                    <table.FlexRender cell={cell} />
                  </TableCell>
                ))}
              </TableRow>
            ))
          )}
        </TableBody>
      </Table>
    </section>
  );
  if (!pager) {
    return region;
  }
  return (
    <div data-slot="data-table-with-pager" className="flex flex-col gap-3">
      {region}
      <nav aria-label={pager.label} className="flex justify-end gap-2">
        <Button
          variant="outline"
          size="sm"
          disabled={!pager.hasPrevious}
          onClick={pager.onPrevious}
        >
          {pager.previousLabel}
        </Button>
        <Button
          variant="outline"
          size="sm"
          disabled={!pager.hasNext}
          onClick={pager.onNext}
        >
          {pager.nextLabel}
        </Button>
      </nav>
    </div>
  );
}

export {
  DataTable,
  type DataTableColumn,
  type DataTablePager,
  type DataTableProps,
  dataTableFeatures,
};
