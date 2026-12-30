<script lang="ts">
	import { invalidateAll } from '$app/navigation';
	import VariantRow from '#lib/VariantRow.svelte';
	import { accents, tilts } from '#lib/groups.js';
	import { t } from '#lib/i18n.js';
	import Icon from '#lib/ui/Icon.svelte';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const profile = $derived(data.profile!);
	const root = $derived(`/profile/${profile.id}`);

	let adding = $state(false);
	const complete = $derived(profile.variants.filter((v) => v.complete).length);
	const reload = () => invalidateAll();
</script>

<header>
	<h2>{t('Variants')}</h2>
	<p>{t('One row per person or device, one column per placeholder. After publishing, every variant gets its own link.')}</p>
</header>

{#if profile.variables.length === 0}
	<section class="card">
		<p><strong>{t('This profile has no placeholders, so it exists in one form only.')}</strong></p>
		<p class="lede">
			{t('Variants are for what differs per person or device, such as a user name. Define a placeholder in step 1 and write it into a field; then it gets a column here.')}
		</p>
		<div class="row">
			<a class="btn" href={root}>{t('Back: payloads')}</a>
			<a class="btn primary" href={`${root}/publish`}>{t('Next: publish')}</a>
		</div>
	</section>
{:else}
	<div class="table-wrap">
		<table style:min-width="{460 + profile.variables.length * 200}px">
			<thead>
				<tr>
					<th scope="col" class="first">{t('Variant')}</th>
					{#each profile.variables as variable (variable.key)}
						<th scope="col">
							{variable.secret ? t('{label}, secret', { label: variable.label }) : variable.label}
							<span class="key"><span class="ph">{`{{${variable.key}}}`}</span></span>
						</th>
					{/each}
					<th scope="col">{t('Status')}</th>
					<th scope="col"><span class="visually-hidden">{t('Action')}</span></th>
				</tr>
			</thead>
			<tbody>
				{#each profile.variants as variant, i (variant.id)}
					<VariantRow
						profileId={profile.id}
						variables={profile.variables}
						{variant}
						colour={accents[i % accents.length]}
						tilt={tilts[i % tilts.length]}
						onchange={reload}
					/>
				{/each}
				{#if adding}
					<VariantRow
						profileId={profile.id}
						variables={profile.variables}
						colour={accents[profile.variants.length % accents.length]}
						tilt={tilts[profile.variants.length % tilts.length]}
						onchange={reload}
						ondone={() => (adding = false)}
					/>
				{/if}
				{#if profile.variants.length === 0 && !adding}
					<tr><td colspan={profile.variables.length + 3} class="muted">{t('No variants yet.')}</td></tr>
				{/if}
			</tbody>
		</table>
	</div>

	<div class="row">
		<button type="button" class="add" onclick={() => (adding = true)} disabled={adding}><Icon name="plus" stroke={2} />{t('Add variant')}</button>
		<a class="missing" href={root}>{t('A column is missing? Back to payloads and placeholders')}</a>
	</div>
	<p class="help">
		{t('A row saves itself as soon as you leave a changed field. Values take effect immediately, also for versions already published and links in use; no new version is needed for that.')}
	</p>

	<div class="foot">
		<span>
			<strong>{t('{complete} of {all} variants complete.', { complete, all: profile.variants.length })}</strong>
			{#if complete < profile.variants.length}{t('Incomplete ones cannot be downloaded yet.')}{/if}
		</span>
		<div class="row">
			<a class="btn" href={root}>{t('Back: payloads')}</a>
			<a class="btn primary" href={`${root}/publish`}>{t('Next: publish')}</a>
		</div>
	</div>
{/if}

<style>
	header {
		display: flex;
		flex-direction: column;
		gap: 6px;
		max-width: 760px;
	}
	header h2 {
		font-size: 24px;
	}
	header p {
		color: var(--muted);
	}
	.table-wrap {
		border-radius: 18px;
	}
	thead th {
		padding: 14px 12px;
		vertical-align: top;
		font-size: 14px;
		color: var(--ink);
	}
	.first {
		min-width: 200px;
	}
	thead th:not(.first) {
		min-width: 150px;
	}
	.key {
		display: block;
		margin-top: 6px;
	}
	.add {
		min-height: 44px;
		padding: 0 16px;
		border-radius: 999px;
		font-size: 14px;
	}
	.missing {
		margin-left: 8px;
		font-size: 14px;
		font-weight: 500;
	}
	.foot {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		padding: 16px 22px;
		background: var(--surface);
		border: 1px solid var(--line);
		border-radius: 18px;
		font-size: 14px;
		color: var(--muted);
	}
	.foot strong {
		color: var(--ink);
	}
</style>
