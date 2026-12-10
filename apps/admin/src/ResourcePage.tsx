import {
	BreadcrumbAncestor,
	BreadcrumbTrail,
} from "@repo/ui/components/breadcrumb-trail";
import { LoadingNotice, QueryErrorAlert } from "@repo/ui/components/feedback";
import { PageHeader, SettingsSection } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { JSX } from "react";
import { errorMessage } from "./api";
import { Lifecycle, ProvisionOperator, RecoverSso } from "./Changes";
import { CollectionView } from "./CollectionView";
import {
	accountMemberships,
	accounts,
	audit,
	type Entity,
	invitations,
	operators,
	organizationMembers,
	organizations,
	projects,
} from "./catalog";
import { useAdminApi } from "./context";
import type { Collection } from "./models";
import { titles } from "./navigation";
import { resourceDetailKey } from "./resources";

function Detail<T extends { id: string }>({
	spec,
	id,
}: {
	spec: Entity<T>;
	id: string;
}): JSX.Element {
	const api = useAdminApi();
	const { resource, noun } = spec;
	const query = useQuery({
		queryKey: resourceDetailKey(resource, id),
		queryFn: ({ signal }) => api.detail(resource, id, spec.schema, signal),
	});
	const row = query.data;
	const name = row ? spec.name(row) : `${noun} details`;
	const change = row && !query.isError ? spec.change(row) : null;
	return (
		<div className="space-y-4">
			<BreadcrumbTrail current={name}>
				<BreadcrumbAncestor>
					<Link to="/$resource" params={{ resource }}>
						{titles[resource]}
					</Link>
				</BreadcrumbAncestor>
			</BreadcrumbTrail>
			<PageHeader
				title={name}
				description={`${noun} details`}
				actions={
					<Button
						size="sm"
						variant="outline"
						disabled={query.isFetching}
						onClick={() => {
							void query.refetch();
						}}
					>
						Refresh details
					</Button>
				}
			/>
			{query.isPending && (
				<LoadingNotice text={`Loading ${noun.toLowerCase()}…`} />
			)}
			{query.isError && (
				<QueryErrorAlert
					title={`Could not load ${noun.toLowerCase()}`}
					message={errorMessage(query.error)}
					retrying={query.isFetching}
					onRetry={() => {
						void query.refetch();
					}}
				/>
			)}
			{row && !query.isError && (
				<div className="settings-sections">
					<SettingsSection title="General">
						<dl className="collection-surface divide-y">
							{[
								{ label: `${noun} ID`, value: <code>{id}</code> },
								...spec.fields.map((field) => ({
									label: field.label,
									value: field.show(row),
								})),
							].map(({ label, value }) => (
								<div
									key={label}
									className="grid gap-1 px-3 py-2 sm:grid-cols-[10rem_minmax(0,1fr)]"
								>
									<dt className="font-medium text-secondary-foreground">
										{label}
									</dt>
									<dd>{value}</dd>
								</div>
							))}
						</dl>
					</SettingsSection>
					{resource === "accounts" && (
						<CollectionView
							nested
							title="Organization memberships"
							scope={{ resource: "memberships", id }}
							spec={accountMemberships}
						/>
					)}
					{resource === "organizations" && (
						<>
							<RecoverSso key={id} id={id} name={name} />
							<CollectionView
								nested
								title="Members"
								scope={{ resource: "members", id }}
								spec={organizationMembers}
							/>
							<CollectionView
								nested
								title="Projects"
								scope={{ resource: "projects", organization: id }}
								spec={projects}
							/>
							<CollectionView
								nested
								title="Invitations"
								scope={{ resource: "invitations", organization: id }}
								spec={invitations}
							/>
						</>
					)}
					{typeof change === "string" ? (
						<SettingsSection title="Lifecycle">
							<p className="text-secondary-foreground">{change}</p>
						</SettingsSection>
					) : (
						<Lifecycle noun={noun} name={name} change={change} />
					)}
				</div>
			)}
		</div>
	);
}

function View<T extends { id: string }>({
	id,
	spec,
}: {
	id?: string | undefined;
	spec: Entity<T>;
}): JSX.Element {
	return id ? (
		<Detail id={id} spec={spec} />
	) : (
		<CollectionView
			title={titles[spec.resource]}
			spec={spec}
			scope={{ resource: spec.resource }}
			action={spec.resource === "operators" ? <ProvisionOperator /> : undefined}
		/>
	);
}

export function ResourcePage({
	resource,
	id,
}: {
	resource: Collection;
	id?: string;
}): JSX.Element {
	switch (resource) {
		case "accounts":
			return <View spec={accounts} id={id} />;
		case "organizations":
			return <View spec={organizations} id={id} />;
		case "projects":
			return <View spec={projects} id={id} />;
		case "invitations":
			return <View spec={invitations} id={id} />;
		case "operators":
			return <View spec={operators} id={id} />;
		case "audit-log":
			return (
				<CollectionView title="Audit log" spec={audit} scope={{ resource }} />
			);
	}
}
