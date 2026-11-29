"use client";

import type { RowData } from "@tanstack/react-table";
import { useTranslations } from "use-intl";

import type { useCursorPages } from "@/modules/admin/lib/use-cursor-pages";
import type { DataTableProps } from "@/shared/ui/data-table";

type KeysetTableProps = Required<
  Pick<DataTableProps<RowData>, "pager" | "loadingText" | "sortable">
>;

/**
 * The kit `DataTable` props every admin keyset list shares, spread onto it:
 * server order (no client sorting of one page), the loading text and the
 * previous/next pager, labelled from the `admin.table` catalogue and driven
 * by `useCursorPages` plus the last response's `nextPageToken` (empty or
 * absent: no next page).
 */
export function useKeysetTable(
  pages: ReturnType<typeof useCursorPages>,
  nextPageToken: string | undefined,
): KeysetTableProps {
  const t = useTranslations("admin.table");
  return {
    sortable: false,
    loadingText: t("loading"),
    pager: {
      label: t("pagination"),
      previousLabel: t("previous"),
      nextLabel: t("next"),
      hasPrevious: pages.hasPrevious,
      hasNext: Boolean(nextPageToken),
      onPrevious: pages.previous,
      onNext: () => pages.next(nextPageToken ?? ""),
    },
  };
}
