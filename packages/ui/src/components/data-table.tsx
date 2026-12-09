import {
	type ColumnDef,
	createSortedRowModel,
	type RowData,
	rowSortingFeature,
	sortFn_basic,
	sortFn_text,
	tableFeatures,
	useTable,
} from "@tanstack/react-table";
import { ArrowDown, ArrowUp, ArrowUpDown } from "lucide-react";
import type { JSX, ReactNode } from "react";
import { cn } from "../lib/utils";
import { Button } from "./ui/button";
import {
	Table,
	TableBody,
	TableCell,
	TableHead,
	TableHeader,
	TableRow,
} from "./ui/table";

type ColumnLayout = {
	kind?: "primary" | "numeric" | "actions";
	mobileLabel?: string;
	headerClassName?: string;
	cellClassName?: string;
};
const columnMeta: ColumnLayout = {};
const features = tableFeatures({
	columnMeta,
	rowSortingFeature,
	sortedRowModel: createSortedRowModel(),
	sortFns: { text: sortFn_text, basic: sortFn_basic },
});
export type DataColumn<T extends RowData> = ColumnDef<typeof features, T>;

type DataTableProps<T extends RowData> = {
	data: T[];
	columns: DataColumn<T>[];
	getRowId: (row: T) => string;
	label: string;
	empty: ReactNode;
	narrowLayout?: "table" | "stacked";
};

export function DataTable<T extends RowData>({
	data,
	columns,
	getRowId,
	label,
	empty,
	narrowLayout = "table",
}: DataTableProps<T>): JSX.Element {
	const table = useTable({
		features,
		data,
		columns,
		getRowId,
		defaultColumn: { enableSorting: false, sortFn: "text" },
		enableMultiSort: false,
	});
	const rows = table.getRowModel().rows;
	return (
		<Table aria-label={label} narrowLayout={narrowLayout}>
			<TableHeader>
				{table.getHeaderGroups().map((group) => (
					<TableRow key={group.id}>
						{group.headers.map((header) => {
							const column = header.column;
							const meta = column.columnDef.meta;
							const sort = column.getIsSorted();
							const SortIcon =
								sort === "asc"
									? ArrowUp
									: sort === "desc"
										? ArrowDown
										: ArrowUpDown;
							return (
								<TableHead
									key={header.id}
									scope="col"
									colSpan={header.colSpan}
									aria-sort={
										sort
											? sort === "asc"
												? "ascending"
												: "descending"
											: undefined
									}
									className={cn(
										meta?.kind === "actions" && "w-px text-right",
										meta?.kind === "numeric" && "text-right",
										meta?.headerClassName,
									)}
								>
									{header.isPlaceholder ? null : column.getCanSort() ? (
										<Button
											variant="ghost"
											size="sm"
											onClick={column.getToggleSortingHandler()}
										>
											<table.FlexRender header={header} />
											<SortIcon aria-hidden="true" />
										</Button>
									) : (
										<table.FlexRender header={header} />
									)}
								</TableHead>
							);
						})}
					</TableRow>
				))}
			</TableHeader>
			<TableBody>
				{rows.length === 0 && (
					<TableRow>
						<TableCell
							colSpan={table.getAllLeafColumns().length}
							variant="empty"
						>
							{empty}
						</TableCell>
					</TableRow>
				)}
				{rows.map((row) => (
					<TableRow key={row.id}>
						{row.getAllCells().map((cell) => {
							const meta = cell.column.columnDef.meta;
							return (
								<TableCell
									key={cell.id}
									variant={meta?.kind === "actions" ? "actions" : "default"}
									{...(meta?.mobileLabel && { mobileLabel: meta.mobileLabel })}
									className={cn(
										meta?.kind === "primary" && "font-medium",
										meta?.kind === "numeric" &&
											"text-right text-muted-foreground tabular-nums",
										meta?.cellClassName,
									)}
								>
									<table.FlexRender cell={cell} />
								</TableCell>
							);
						})}
					</TableRow>
				))}
			</TableBody>
		</Table>
	);
}
