<script lang="ts">
	import { goto, invalidateAll } from '$app/navigation';
	import { formatDate, profileStatus, readFile, send, type ImportResult, type Profile, type ProfileSummary } from '#lib';
	import { groupColour, groupOf, groups, tilts, type Group } from '#lib/groups.js';
	import { t } from '#lib/i18n.js';
	import Icon from '#lib/ui/Icon.svelte';
	import Signature from '#lib/ui/Signature.svelte';
	import Tile from '#lib/ui/Tile.svelte';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	const kindOf = (id: string) => data.kinds.find((k) => k.id === id);
	/** Name of each group in the language of the instance, taken from the kinds. */
	const groupLabel = $derived(
		Object.fromEntries(data.kinds.map((k) => [groupOf(k), k.category])) as Partial<Record<Group, string>>
	);

	type Filter = 'all' | 'changed' | 'published' | 'archived';
	let filter = $state<Filter>('all');
	const matches: Record<Filter, (p: ProfileSummary) => boolean> = {
		all: (p) => !p.archived,
		changed: (p) => !p.archived && p.latest_version !== null && p.draft_dirty,
		published: (p) => !p.archived && p.latest_version !== null && !p.draft_dirty,
		archived: (p) => p.archived
	};
	const filters = $derived(
		(
			[
				['all', t('All')],
				['changed', t('Draft changed')],
				['published', t('Published')],
				['archived', t('Archived')]
			] as [Filter, string][]
		)
			.map(([id, label]) => ({ id, label, count: data.profiles.filter(matches[id]).length }))
			// The archive only shows up once something is in it.
			.filter((f) => f.id !== 'archived' || f.count > 0)
	);
	const shown = $derived(data.profiles.filter(matches[filter]));

	/** What a card says about its profile, and the one step that most likely comes next. */
	function card(p: ProfileSummary) {
		const kinds = p.kinds.map(kindOf);
		const open = `/profile/${p.id}`;
		const next = p.archived
			? null
			: p.latest_version === null
				? { href: open, label: t('Continue editing') }
				: p.draft_dirty
					? { href: `${open}/publish`, label: t('Publish changes') }
					: { href: `${open}/publish#links`, label: t('Create link') };
		const facts =
			p.latest_version === null
				? [t('No version yet')]
				: [
						t('Version {version}', { version: p.latest_version }),
						p.variant_count === 0 ? t('no variants') : p.variant_count === 1 ? t('1 variant') : t('{count} variants', { count: p.variant_count }),
						p.link_count === 0 ? t('no link') : p.link_count === 1 ? t('1 link') : t('{count} links', { count: p.link_count })
					];
		return {
			open,
			next,
			group: groupOf(kinds[0]),
			tiles: kinds.slice(0, 5).map((k) => groupOf(k)),
			more: Math.max(0, kinds.length - 5),
			// Each kind once: three mail accounts read as “Mail account”.
			contents: [...new Set(kinds.map((k, i) => k?.label ?? p.kinds[i]))].join(', '),
			meta: [...facts, t('changed {date}', { date: formatDate(p.updated_at) })].join(' · ')
		};
	}

	let creating = $state(false);
	let error = $state('');
	async function create() {
		creating = true;
		error = '';
		try {
			const profile = await send<Profile>('POST', '/profiles', { name: t('New profile') });
			await goto(`/profile/${profile.id}?new`);
		} catch (e) {
			error = e instanceof Error ? e.message : t('Creating failed.');
			creating = false;
		}
	}

	let imported = $state<ImportResult | null>(null);
	let importing = $state(false);
	let dragging = $state(false);
	async function importFile(file: File | undefined) {
		if (!file || importing) return;
		importing = true;
		error = '';
		imported = null;
		try {
			if (file.size > 1_400_000) throw new Error(t('The file is larger than 1.4 MB.'));
			imported = await send<ImportResult>('POST', '/profiles/import', { file: await readFile(file) });
			await invalidateAll();
		} catch (e) {
			error = e instanceof Error ? e.message : t('Import failed.');
		} finally {
			importing = false;
		}
	}
	function picked(event: Event) {
		const input = event.currentTarget as HTMLInputElement;
		importFile(input.files?.[0]);
		input.value = '';
	}
	function dropped(event: DragEvent) {
		event.preventDefault();
		dragging = false;
		importFile(event.dataTransfer?.files[0]);
	}
</script>

<div class="top">
	<div class="intro">
		<Signature />
		<h1>{t('Profiles')}</h1>
		<p>{t('The colour of a card shows what is mainly inside. Only a published version reaches a device.')}</p>
	</div>
	<div class="row">
		<label class="btn">
			{importing ? t('Importing …') : t('Import')}
			<input class="visually-hidden" type="file" accept=".mobileconfig,application/x-apple-aspen-config" onchange={picked} disabled={importing} />
		</label>
		<button class="primary" onclick={create} disabled={creating}><Icon name="plus" stroke={2} />{t('New profile')}</button>
	</div>
</div>

{#if error}<p class="alert" role="alert">{error}</p>{/if}

{#if imported}
	{const raw = $derived(imported.imported.filter((i) => i.mode === 'raw').length)}
	<section class="card" role="status">
		<h2>{t('“{name}” has been imported.', { name: imported.profile.name })}</h2>
		<ul class="imported">
			{#each imported.imported as item, i (i)}
				<li>{item.title}{#if item.mode === 'raw'} <span class="pill">{t('unchanged as XML')}</span>{/if}</li>
			{/each}
		</ul>
		{#if raw > 0}
			<p class="lede">
				{raw === 1
					? t('One payload fits no form and is therefore kept unchanged as XML. Nothing is lost.')
					: t('{count} payloads fit no form and are therefore kept unchanged as XML. Nothing is lost.', { count: raw })}
			</p>
		{/if}
		<p class="lede">
			{#if imported.kept_identity}
				{t('The identifier and UUID come from the file: a version from conf:etti replaces the existing profile on the device.')}
			{:else}
				{t('The identifier of the file is already taken here. The profile got its own and sits next to the existing one on the device.')}
			{/if}
		</p>
		<div class="row">
			<a class="btn primary" href={`/profile/${imported.profile.id}`}>{t('Go to profile')}</a>
			<button onclick={() => (imported = null)}>{t('Close')}</button>
		</div>
	</section>
{/if}

<div class="bar">
	<div class="filters" role="group" aria-label={t('Show')}>
		{#each filters as f (f.id)}
			<button type="button" class="filter" aria-pressed={filter === f.id} onclick={() => (filter = f.id)}>
				{f.label} <span>{f.count}</span>
			</button>
		{/each}
	</div>
	<ul class="legend" aria-label={t('Legend')}>
		{#each groups as group (group)}
			{#if groupLabel[group]}<li style:background={groupColour(group)}>{groupLabel[group]}</li>{/if}
		{/each}
	</ul>
</div>

<div class="grid">
	{#each shown as profile (profile.id)}
		{const view = $derived(card(profile))}
		{const status = $derived(profileStatus(profile))}
		<article data-group={view.group}>
			<div class="head">
				<span class="tiles">
					{#each view.tiles as icon, i (i)}<Tile {icon} tilt={tilts[i % tilts.length]} />{/each}
					{#if view.more}<span class="more">+{view.more}</span>{/if}
				</span>
				<span class={['pill', 'on-colour', status.tone]}>{status.text}</span>
			</div>
			<h2><a href={view.open}>{profile.name}</a></h2>
			<p class="contents">{view.contents || t('No payloads yet')}</p>
			<p class="meta">{view.meta}</p>
			<div class="foot">
				{#if view.next}<a class="next" href={view.next.href}>{view.next.label}</a>{/if}
				<a class="open" href={view.open}>{t('Open')}</a>
			</div>
		</article>
	{/each}
	{#if filter === 'all'}
		<button
			type="button"
			class={['new', { dragging }]}
			onclick={create}
			disabled={creating}
			ondragover={(e) => (e.preventDefault(), (dragging = true))}
			ondragleave={() => (dragging = false)}
			ondrop={dropped}
		>
			<span class="plus"><Icon name="plus" stroke={2} /></span>
			<span class="title">{t('New profile')}</span>
			<span class="hint">{importing ? t('Importing …') : t('or drop a .mobileconfig here')}</span>
		</button>
	{:else if shown.length === 0}
		<p class="muted">{t('No profile matches this filter.')}</p>
	{/if}
</div>

<style>
	.top,
	.bar {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		justify-content: space-between;
		gap: 20px;
	}
	.bar {
		align-items: center;
		gap: 14px;
	}
	.intro {
		display: flex;
		flex-direction: column;
		gap: 10px;
		max-width: 620px;
	}
	.intro p {
		font-size: 16px;
		color: var(--muted);
	}
	.filters,
	.legend {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.filter {
		min-height: 40px;
		padding: 0 14px;
		border-radius: 999px;
		font-size: 14px;
		font-weight: 500;
	}
	.filter span {
		opacity: 0.75;
	}
	.filter[aria-pressed='true'] {
		background: var(--ink);
		border-color: var(--ink);
		color: var(--on-ink);
	}
	.legend {
		gap: 6px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.legend li {
		display: inline-flex;
		align-items: center;
		min-height: 28px;
		padding: 0 12px;
		border-radius: 999px;
		color: var(--on-pastel);
		font-size: 13px;
		font-weight: 600;
	}
	.imported {
		margin: 0;
		padding-left: 20px;
	}

	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(320px, 100%), 1fr));
		gap: 20px;
	}
	article,
	.new {
		min-height: 250px;
		box-sizing: border-box;
		padding: 22px;
		border-radius: 22px;
	}
	article {
		display: flex;
		flex-direction: column;
		gap: 14px;
	}
	/* The status always has a line of its own, so that it sits at the same height on every card. */
	.head {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 12px;
	}
	.tiles {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		min-width: 0;
		/* The height of a tile, also for a profile without payloads. */
		min-height: 40px;
	}
	.more {
		font-size: 14px;
		font-weight: 600;
	}
	article h2 {
		font-size: 23px;
		overflow-wrap: anywhere;
	}
	article a {
		color: var(--ink);
	}
	article h2 a {
		text-decoration: none;
	}
	article h2 a:hover {
		text-decoration: underline;
	}
	.contents {
		font-size: 14px;
		font-weight: 500;
	}
	.meta {
		font-size: 13px;
	}
	.foot {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		margin-top: auto;
	}
	.next {
		display: inline-flex;
		align-items: center;
		min-height: 40px;
		padding: 0 14px;
		border-radius: 10px;
		background: var(--ink);
		color: var(--on-ink);
		font-size: 14px;
		font-weight: 600;
		text-decoration: none;
	}
	.next:hover {
		background: var(--ink-hover);
		color: var(--on-ink);
	}
	.open {
		margin-left: auto;
		padding: 10px 0;
		font-size: 14px;
		font-weight: 600;
	}

	.new {
		flex-direction: column;
		gap: 12px;
		border: 2px dashed var(--dash);
		background: none;
		text-align: center;
		font-weight: 400;
	}
	.new:hover:not(:disabled),
	.new.dragging {
		border-color: var(--ink);
		background: var(--surface);
	}
	.plus {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 48px;
		height: 48px;
		border-radius: 14px;
		background: var(--ink);
		color: var(--on-ink);
	}
	.title {
		font-family: var(--display);
		font-weight: 600;
		font-size: 19px;
	}
	.hint {
		font-size: 14px;
		color: var(--muted);
	}
</style>
