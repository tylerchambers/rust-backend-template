import { Search, X } from "lucide-react";
import {
	type ComponentProps,
	type JSX,
	type ReactNode,
	useId,
	useRef,
} from "react";
import { cn } from "../lib/utils";
import { Button } from "./ui/button";
import { Input } from "./ui/input";

export function CollectionToolbar({
	as: Element = "div",
	children,
	controls,
	className,
}: {
	as?: "div" | "header";
	children: ReactNode;
	controls?: ReactNode;
	className?: string;
}): JSX.Element {
	return (
		<Element className={cn("collection-toolbar", className)}>
			{children}
			{controls}
		</Element>
	);
}

type FilterProps = Omit<
	ComponentProps<"input">,
	"type" | "value" | "onChange" | "onKeyDown" | "ref"
> & {
	label: string;
	placeholder: string;
	value: string;
	onValueChange: (value: string) => void;
};

export function CollectionFilter({
	label,
	placeholder,
	value,
	onValueChange,
	id,
	className,
	...props
}: FilterProps): JSX.Element {
	const generatedId = useId();
	const inputId = id ?? generatedId;
	const input = useRef<HTMLInputElement>(null);
	function clear(): void {
		onValueChange("");
		input.current?.focus();
	}
	return (
		<div className={cn("relative w-48 max-w-full min-w-0", className)}>
			<label htmlFor={inputId} className="sr-only">
				{label}
			</label>
			<Search
				aria-hidden="true"
				className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground"
			/>
			<Input
				{...props}
				id={inputId}
				ref={input}
				type="search"
				placeholder={placeholder}
				value={value}
				className={cn(
					"pl-8 [&::-webkit-search-cancel-button]:appearance-none",
					value && "pr-10 pointer-coarse:pr-12",
				)}
				onChange={(event) => onValueChange(event.currentTarget.value)}
				onKeyDown={(event) => {
					if (
						event.key === "Escape" &&
						value &&
						!event.nativeEvent.isComposing
					) {
						event.preventDefault();
						clear();
					}
				}}
			/>
			{value && (
				<Button
					aria-label="Clear filter"
					title="Clear filter"
					variant="ghost"
					size="icon-sm"
					className="absolute inset-y-0 right-px my-auto text-secondary-foreground"
					onClick={clear}
				>
					<X aria-hidden="true" />
				</Button>
			)}
		</div>
	);
}
