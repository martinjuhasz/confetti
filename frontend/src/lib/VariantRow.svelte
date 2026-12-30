<script lang="ts">
	import { untrack } from 'svelte';
	import { ApiError, send, type Variable, type Variant } from '#lib';
	import { t } from '#lib/i18n.js';
	import Tile from '#lib/ui/Tile.svelte';

	interface Props {
		profileId: number;
		variables: Variable[];
		/** Absent for the row of a variant that is not created yet. */
		variant?: Variant;
		colour: string;
		tilt: number;
		/** After every change: reload the state. */
		onchange: () => Promise<void>;
		/** Closes the row of a new variant. */
		ondone?: () => void;
	}
	let { profileId, variables, variant, colour, tilt, onchange, ondone }: Props = $props();
	const base = $derived(`/profiles/${profileId}/variants`);

	// The row keeps what is typed; the stored variant only fills it once.
	let name = $state(untrack(() => variant?.name ?? ''));
	let values = $state<Record<string, string>>(untrack(() => ({ ...(variant?.values ?? {}) })));
	/** Newly typed secret values; an empty one keeps what is stored. */
	let secrets = $state<Record<string, string>>({});
	let errors = $state<Record<string, string>>({});
	let failure = $state('');
	let busy = $state(false);
	let saved = $state(false);

	const stored = (key: string) => variant?.secrets.includes(key) ?? false;
	const missing = $derived(
		variables.filter((v) => (v.secret ? !stored(v.key) && !secrets[v.key] : !(values[v.key] ?? '').trim())).length
	);

	async function save() {
		if (!name.trim()) return;
		busy = true;
		failure = '';
		errors = {};
		saved = false;
		const body = { name, values, secrets: Object.fromEntries(Object.entries(secrets).filter(([, value]) => value !== '')) };
		try {
			await (variant ? send('PUT', `${base}/${variant.id}`, body) : send('POST', base, body));
			await onchange();
			secrets = {};
			saved = true;
			ondone?.();
		} catch (e) {
			if (e instanceof ApiError && e.fields.length) errors = Object.fromEntries(e.fields.map((f) => [f.field, f.message]));
			failure = e instanceof ApiError ? (e.fields[0]?.message ?? e.message) : t('Saving failed.');
		} finally {
			busy = false;
		}
	}
	/** A stored variant saves itself whenever a field is left changed; a new one waits for its button. */
	const changed = () => {
		saved = false;
		if (variant) save();
	};
	async function remove() {
		if (!variant) return ondone?.();
		if (!confirm(t('Remove “{name}”? The links of this variant will stop working afterwards.', { name: variant.name }))) return;
		failure = '';
		try {
			await send('DELETE', `${base}/${variant.id}`);
			await onchange();
		} catch (e) {
			failure = e instanceof Error ? e.message : t('That did not work.');
		}
	}
	const who = $derived(name.trim() || t('the new variant'));
	const focusNew = (input: HTMLInputElement) => {
		if (!variant) input.focus();
	};
</script>

<tr>
	<th scope="row">
		<span class="name">
			<Tile size={28} {tilt} background={colour} />
			<input
				type="text"
				aria-label={t('Name of the variant')}
				bind:value={name}
				maxlength="60"
				onchange={changed}
				aria-invalid={errors.name ? 'true' : undefined}
				{@attach focusNew}
			/>
		</span>
	</th>
	{#each variables as variable (variable.key)}
		<td>
			{#if variable.secret}
				<input
					type="password"
					autocomplete="new-password"
					aria-label={t('{label} for {name}', { label: variable.label, name: who })}
					bind:value={secrets[variable.key]}
					placeholder={stored(variable.key) ? t('stored') : t('missing')}
					class={{ missing: !stored(variable.key) && !secrets[variable.key] }}
					onchange={changed}
					aria-invalid={errors[variable.key] ? 'true' : undefined}
				/>
			{:else}
				<input
					type="text"
					aria-label={t('{label} for {name}', { label: variable.label, name: who })}
					bind:value={values[variable.key]}
					placeholder={t('missing')}
					class={{ missing: !(values[variable.key] ?? '').trim() }}
					autocapitalize="none"
					spellcheck="false"
					onchange={changed}
					aria-invalid={errors[variable.key] ? 'true' : undefined}
				/>
			{/if}
		</td>
	{/each}
	<td class="state">
		{#if failure}
			<span class="field-error" role="alert">{failure}</span>
		{:else if !variant}
			<span class="muted">{t('not created yet')}</span>
		{:else if missing === 0}
			<span class="complete"><svg aria-hidden="true" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 8.5l3 3 6-7" /></svg>{t('complete')}</span>
		{:else}
			<span class="incomplete">{missing === 1 ? t('1 value missing') : t('{count} values missing', { count: missing })}</span>
		{/if}
		<span class="visually-hidden" role="status">{saved ? t('Saved.') : ''}</span>
	</td>
	<td class="actions">
		{#if variant}
			<button type="button" class="link danger" onclick={remove} disabled={busy}>{t('Remove')}</button>
		{:else}
			<span class="row">
				<button type="button" class="small primary" onclick={save} disabled={busy || !name.trim()}>{t('Create')}</button>
				<button type="button" class="small" onclick={remove} disabled={busy}>{t('Discard')}</button>
			</span>
		{/if}
	</td>
</tr>

<style>
	.name {
		display: flex;
		align-items: center;
		gap: 10px;
	}
	input.missing {
		border-color: var(--warn-line);
	}
	.state {
		font-weight: 600;
		white-space: nowrap;
	}
	.state .field-error {
		white-space: normal;
	}
	.state .muted {
		font-weight: 400;
	}
	.complete {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		color: var(--ok);
	}
	.incomplete {
		color: var(--warn);
	}
	.row {
		flex-wrap: nowrap;
		justify-content: flex-end;
	}
</style>
