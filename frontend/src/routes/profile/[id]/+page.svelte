<script lang="ts">
	import { tick } from 'svelte';
	import { invalidateAll } from '$app/navigation';
	import { api, send, type KindSpec, type Payload, type PayloadBody } from '#lib';
	import PayloadForm from '#lib/PayloadForm.svelte';
	import PlaceholdersCard from '#lib/PlaceholdersCard.svelte';
	import { groupColour, groupOf, groups } from '#lib/groups.js';
	import { t } from '#lib/i18n.js';
	import Icon from '#lib/ui/Icon.svelte';
	import Tile from '#lib/ui/Tile.svelte';
	import XmlDialog from '#lib/ui/XmlDialog.svelte';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const profile = $derived(data.profile!);
	const base = $derived(`/profiles/${profile.id}`);
	const kindOf = (id: string) => data.kinds.find((k) => k.id === id);
	/** The kinds by group, in the fixed order of the groups. */
	const picker = $derived(
		groups
			.map((group) => ({ group, kinds: data.kinds.filter((k) => groupOf(k) === group) }))
			.filter((block) => block.kinds.length > 0)
	);

	/** The one open card: the ID of a stored payload, or `new` for the one being added. */
	let open = $state<number | 'new' | null>(null);
	let adding = $state<KindSpec | null>(null);
	let dirty = $state(false);
	let failure = $state('');
	let list = $state<HTMLElement>();

	/** Before another card opens, the open one must not lose work unasked. */
	const mayLeave = () => !dirty || confirm(t('Discard the changes that are not saved?'));
	function toggle(id: number) {
		if (!mayLeave()) return;
		open = open === id ? null : id;
		adding = null;
		dirty = false;
	}
	async function add(kind: KindSpec) {
		if (!mayLeave()) return;
		adding = kind;
		open = 'new';
		dirty = false;
		await tick();
		const card = list?.querySelector<HTMLElement>('li.new');
		card?.scrollIntoView({ behavior: 'smooth', block: 'start' });
		card?.querySelector<HTMLElement>('input, select, textarea')?.focus({ preventScroll: true });
	}
	function close() {
		open = null;
		adding = null;
		dirty = false;
	}

	async function save(body: PayloadBody, id?: number) {
		// The form shows per-field errors itself; so do not catch them here.
		await (id === undefined ? send('POST', `${base}/payloads`, body) : send('PUT', `${base}/payloads/${id}`, body));
		await invalidateAll();
		close();
	}
	async function remove(payload: Payload) {
		if (!confirm(t('Remove “{title}” from the draft?', { title: payload.title }))) return;
		failure = '';
		try {
			await send('DELETE', `${base}/payloads/${payload.id}`);
			await invalidateAll();
			close();
		} catch (e) {
			failure = e instanceof Error ? e.message : t('That did not work.');
		}
	}

	let preview = $state<{ title: string; xml: string } | null>(null);
	async function showPreview() {
		failure = '';
		try {
			preview = { title: t('Preview of the draft'), xml: (await api<{ xml: string }>(`${base}/preview`)).xml };
		} catch (e) {
			failure = e instanceof Error ? e.message : t('That did not work.');
		}
	}

	const count = (n: number, one: string, many: string) => (n === 1 ? one : t(many, { count: n }));
	const next = $derived(
		profile.variables.length > 0
			? { href: `/profile/${profile.id}/variants`, label: t('Next: variants') }
			: { href: `/profile/${profile.id}/publish`, label: t('Next: publish') }
	);
</script>

<div class="split">
	<div class="main stack">
		<header>
			<h2>{t('Payloads')}</h2>
			<p>{t('One payload after the other: add it, fill it in, save it. What differs per person goes into the field as a placeholder.')}</p>
		</header>

		{#if failure}<p class="alert" role="alert">{failure}</p>{/if}

		{#if profile.payloads.length === 0 && !adding}
			<p class="empty">{t('No payloads yet. Choose a kind below.')}</p>
		{/if}
		<ul class="payloads" bind:this={list}>
			{#each profile.payloads as payload (payload.id)}
				{const kind = $derived(kindOf(payload.kind))}
				{const summary = $derived(kind ? payload.fields[kind.summary] : undefined)}
				{const expanded = $derived(open === payload.id)}
				<li style:background={groupColour(groupOf(kind))}>
					<button type="button" class="toggle" aria-expanded={expanded} onclick={() => toggle(payload.id)} disabled={!kind}>
						<Tile icon={groupOf(kind)} size={42} />
						<span class="what">
							<span class="kind">{kind?.label ?? payload.title}</span>
							{#if typeof summary === 'string' && summary}<span class="summary">{summary}</span>{/if}
						</span>
						{#if expanded && dirty}<span class="pill on-colour">{t('in progress')}</span>{/if}
						{#if kind}<Icon name={expanded ? 'up' : 'down'} size={18} stroke={2} />{/if}
					</button>
					{#if expanded && kind}
						<div class="panel">
							<PayloadForm
								{kind}
								{payload}
								siblings={profile.payloads}
								onsave={(body) => save(body, payload.id)}
								onremove={() => remove(payload)}
								ondirty={(d) => (dirty = d)}
							/>
						</div>
					{:else if !kind}
						<div class="panel">
							<p class="lede">{t('This version of conf:etti has no form for this kind.')}</p>
							<button type="button" class="link danger" onclick={() => remove(payload)}>{t('Remove payload')}</button>
						</div>
					{/if}
				</li>
			{/each}
			{#if adding}
				<li class="new" style:background={groupColour(groupOf(adding))}>
					<div class="toggle">
						<Tile icon={groupOf(adding)} size={42} />
						<span class="what"><span class="kind">{adding.label}</span></span>
						<span class="pill on-colour">{t('new')}</span>
					</div>
					<div class="panel">
						{#key adding.id}
							<PayloadForm kind={adding} siblings={profile.payloads} onsave={(body) => save(body)} oncancel={close} ondirty={(d) => (dirty = d)} />
						{/key}
					</div>
				</li>
			{/if}
		</ul>

		<section class="stack">
			<header>
				<h2 class="sub">{t('Add a payload')}</h2>
				<p>{t('Choose a kind. The new payload opens above in the colour of its group and you fill it in right away.')}</p>
			</header>
			<div class="picker">
				{#each picker as block (block.group)}
					<section style:background={groupColour(block.group)}>
						<h3><Tile icon={block.group} size={32} />{block.kinds[0].category}</h3>
						<div class="kinds">
							{#each block.kinds as kind (kind.id)}
								<button type="button" onclick={() => add(kind)}><span>{kind.label}</span><Icon name="plus" stroke={2} /></button>
							{/each}
						</div>
					</section>
				{/each}
			</div>
		</section>
	</div>

	<div class="rail stack">
		<PlaceholdersCard {profile} onchange={invalidateAll} />
		<aside class="card" aria-label={t('Next')}>
			<p class="sum">
				<strong>
					{count(profile.payloads.length, t('1 payload'), '{count} payloads')}, {count(profile.variables.length, t('1 placeholder'), '{count} placeholders')}.
				</strong>
				{#if dirty}{t('One payload is not saved yet.')}{/if}
			</p>
			<a class="btn primary" href={next.href}>{next.label}</a>
			<button type="button" onclick={showPreview} disabled={profile.payloads.length === 0}>{t('Preview')}</button>
			<p class="help">{t('Without placeholders there is one profile for everybody; the step “Variants” is skipped then.')}</p>
		</aside>
	</div>
</div>

<XmlDialog bind:preview />

<style>
	header {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	header h2 {
		font-size: 24px;
	}
	header h2.sub {
		font-size: 20px;
	}
	header p {
		color: var(--muted);
	}
	.empty {
		padding: 22px;
		border: 2px dashed #b9b9c8;
		border-radius: 20px;
		color: var(--muted);
	}
	.payloads {
		display: flex;
		flex-direction: column;
		gap: 10px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.payloads:empty {
		display: none;
	}
	.payloads li {
		border-radius: 20px;
		scroll-margin-top: 16px;
	}
	.toggle {
		display: flex;
		align-items: center;
		justify-content: flex-start;
		gap: 16px;
		width: 100%;
		min-height: 76px;
		box-sizing: border-box;
		padding: 16px 20px;
		border: 0;
		border-radius: 20px;
		background: transparent;
		color: var(--ink);
		font-weight: 400;
		text-align: left;
	}
	button.toggle:disabled {
		opacity: 1;
		cursor: default;
	}
	.what {
		display: flex;
		flex-direction: column;
		gap: 2px;
		flex: 1;
		min-width: 0;
	}
	.kind {
		font-family: var(--display);
		font-size: 20px;
		font-weight: 700;
	}
	.summary {
		font-size: 14px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.panel {
		margin: 0 8px 8px;
		padding: 22px;
		border-radius: 14px;
		background: var(--surface);
	}
	.payloads li:has(.panel) {
		padding-bottom: 8px;
	}
	.payloads li .panel {
		margin-bottom: 0;
	}

	.picker {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
	}
	.picker section {
		flex: 1 1 300px;
		min-width: 0;
		box-sizing: border-box;
		display: flex;
		flex-direction: column;
		gap: 14px;
		padding: 18px;
		border-radius: 20px;
	}
	.picker h3 {
		display: flex;
		align-items: center;
		gap: 10px;
		font-size: 18px;
	}
	.kinds {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
		gap: 8px;
	}
	.kinds button {
		justify-content: space-between;
		min-height: 48px;
		padding: 8px 14px;
		border: 0;
		font-size: 14px;
		font-weight: 500;
		line-height: 1.25;
		text-align: left;
	}
	.kinds button:hover {
		box-shadow: inset 0 0 0 2px var(--ink);
	}
	.sum {
		font-size: 14px;
	}
	.rail .card {
		gap: 12px;
	}
	@media (max-width: 640px) {
		.panel {
			padding: 16px;
		}
	}
</style>
