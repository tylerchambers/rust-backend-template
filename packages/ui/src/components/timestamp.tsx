import type { JSX } from "react";

const formatter = new Intl.DateTimeFormat(undefined, {
	dateStyle: "medium",
	timeStyle: "medium",
});

export function Timestamp({
	value,
	className,
}: {
	value: string;
	className?: string;
}): JSX.Element {
	const parsed = new Date(value);
	const formatted = Number.isNaN(parsed.getTime())
		? value
		: formatter.format(parsed);
	return (
		<time dateTime={value} title={value} className={className}>
			{formatted}
		</time>
	);
}
