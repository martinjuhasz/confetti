<script lang="ts">
	import { ApiError, send, type Profile, type Variable, type Variant } from '#lib';
	import { t } from '#lib/i18n.js';

	interface Props {
		profile: Profile;
		/** After every change: reload the state. */
		onchange: () => Promise<void>;
	}
	let { profile, onchange }: Props = $props();
	const base = $derived(`/profiles/${profile.id}`);

	let failure = $state('');
	let errors = $state<Record<string, string>>({});
	let busy = $state(false);

	async function run(work: () => Promise<unknown>): Promise<boolean> {
		busy = true;
		failure = '';
		errors = {};
		try {
			await work();
			await onchange();
			return true;
		} catch (e) {
			if (e instanceof ApiError && e.fields.length) errors = Object.fromEntries(e.fields.map((f) => [f.field, f.message]));
			failure = e instanceof Error ? e.message : t('That did not work.');
			return false;
		} finally {
			busy = false;
		}
	}

	// Placeholders
	let editingVariables = $state(false);
	let draft = $state<Variable[]>([]);
	function editVariables() {
		draft = profile.variables.map((v) => ({ ...v }));
		if (draft.length === 0) draft.push({ key: '', label: '', secret: false });
		editingVariables = true;
		failure = '';
		errors = {};
	}
	async function saveVariables(event: SubmitEvent) {
		event.preventDefault();
		const removed = profile.variables.filter((old) => !draft.some((v) => v.key === old.key));
		if (
			removed.length &&
			profile.variants.length &&
			!confirm(
				t('Removing {placeholders} also removes the values of all variants for it. Continue?', {
					placeholders: removed.map((v) => `{{${v.key}}}`).join(', ')
				})
			)
		)
			return;
		if (await run(() => send('PUT', `${base}/variables`, { variables: draft }))) editingVariables = false;
	}

	// Variants
	/** `0`: new variant; otherwise the ID of the one being edited; `null`: no form open. */
	let editing = $state<number | null>(null);
	let name = $state('');
	let values = $state<Record<string, string>>({});
	let secrets = $state<Record<string, string>>({});
	function edit(variant?: Variant) {
		editing = variant?.id ?? 0;
		name = variant?.name ?? '';
		values = { ...(variant?.values ?? {}) };
		secrets = {};
		failure = '';
		errors = {};
	}
	const current = $derived(profile.variants.find((v) => v.id === editing));
	async function saveVariant(event: SubmitEvent) {
		event.preventDefault();
		// Secret values left empty stay as they are.
		const changed = Object.fromEntries(Object.entries(secrets).filter(([, value]) => value !== ''));
		const body = { name, values, secrets: changed };
		const done = await run(() =>
			editing ? send('PUT', `${base}/variants/${editing}`, body) : send('POST', `${base}/variants`, body)
		);
		if (done) editing = null;
	}
	const remove = (variant: Variant) =>
		confirm(t('Remove “{name}”? The links of this variant will stop working afterwards.', { name: variant.name })) &&
		run(() => send('DELETE', `${base}/variants/${variant.id}`));
</script>

<section class="card">
	<h2>{t('Variants')}</h2>
	<p class="muted">
		{t('One profile in several forms, for example per person or device: define placeholders, write them into the fields of the payloads and give each variant its values. Every link then belongs to a variant.')}
		{t('A placeholder is written like this:')}
		<code>{'{{name}}'}</code>
	</p>

	{#if failure}<p class="error" role="alert">{failure}</p>{/if}

	{#if editingVariables}
		<form onsubmit={saveVariables}>
			{#each draft as variable, i (i)}
				<div class="row variable">
					<label>
						<span class="label">{t('Placeholder')}</span>
						<input
							type="text"
							bind:value={variable.key}
							placeholder={t('user')}
							maxlength="30"
							autocapitalize="none"
							spellcheck="false"
							aria-invalid={errors[`variables.${i}.key`] ? 'true' : undefined}
						/>
					</label>
					<label class="grow">
						<span class="label">{t('Label')}</span>
						<input type="text" bind:value={variable.label} placeholder={t('User name')} maxlength="60" aria-invalid={errors[`variables.${i}.label`] ? 'true' : undefined} />
					</label>
					<label class="check">
						<input type="checkbox" bind:checked={variable.secret} />
						<span>{t('secret')}</span>
					</label>
					<button type="button" onclick={() => draft.splice(i, 1)}>{t('Remove')}</button>
				</div>
				{#each [errors[`variables.${i}.key`], errors[`variables.${i}.label`]] as problem, n (n)}
					{#if problem}<p class="field-error" role="alert">{problem}</p>{/if}
				{/each}
			{/each}
			<p class="help">
				{t('The placeholder consists of lowercase letters, digits and underscores. Secret values are stored encrypted and never shown again.')}
			</p>
			<div class="row">
				<button type="button" onclick={() => draft.push({ key: '', label: '', secret: false })} disabled={draft.length >= 20}>
					{t('Another placeholder')}
				</button>
				<button type="submit" class="primary" disabled={busy}>{t('Save')}</button>
				<button type="button" onclick={() => (editingVariables = false)} disabled={busy}>{t('Cancel')}</button>
			</div>
		</form>
	{:else}
		<div class="row between">
			<p class="placeholders">
				{#if profile.variables.length === 0}
					<span class="muted">{t('No placeholders: the profile exists in one form only.')}</span>
				{:else}
					{#each profile.variables as variable (variable.key)}
						<span class="tag"><code>{`{{${variable.key}}}`}</code> {variable.secret ? t('{label}, secret', { label: variable.label }) : variable.label}</span>{' '}
					{/each}
				{/if}
			</p>
			<button onclick={editVariables}>{profile.variables.length ? t('Change placeholders') : t('Define placeholders')}</button>
		</div>
	{/if}

	{#if profile.variables.length > 0 && !editingVariables}
		{#if profile.variants.length > 0}
			<div class="table-wrap">
				<table>
					<thead>
						<tr><th>{t('Variant')}</th>{#each profile.variables as variable (variable.key)}<th>{variable.label}</th>{/each}<th></th></tr>
					</thead>
					<tbody>
						{#each profile.variants as variant (variant.id)}
							<tr>
								<td>{variant.name}{#if !variant.complete} <span class="tag warn">{t('values missing')}</span>{/if}</td>
								{#each profile.variables as variable (variable.key)}
									<td>
										{#if variable.secret}{variant.secrets.includes(variable.key) ? t('stored') : '–'}{:else}{variant.values[variable.key] ??
												'–'}{/if}
									</td>
								{/each}
								<td class="row">
									<button onclick={() => edit(variant)}>{t('Edit')}</button>
									<button class="danger" onclick={() => remove(variant)}>{t('Remove')}</button>
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}

		{#if editing !== null}
			<form class="variant" onsubmit={saveVariant}>
				<h3>{current ? t('Edit {name}', { name: current.name }) : t('New variant')}</h3>
				<label class="field">
					<span class="label">{t('Name')}&nbsp;*</span>
					<input type="text" bind:value={name} maxlength="60" required aria-invalid={errors.name ? 'true' : undefined} />
					{#if errors.name}<span class="field-error" role="alert">{errors.name}</span>{/if}
				</label>
				{#each profile.variables as variable (variable.key)}
					<label class="field">
						<span class="label">{variable.label} <code>{`{{${variable.key}}}`}</code></span>
						{#if variable.secret}
							<input
								type="password"
								autocomplete="new-password"
								bind:value={secrets[variable.key]}
								placeholder={current?.secrets.includes(variable.key) ? t('stored – leave empty to keep it') : ''}
								aria-invalid={errors[variable.key] ? 'true' : undefined}
							/>
						{:else}
							<input type="text" bind:value={values[variable.key]} autocapitalize="none" spellcheck="false" aria-invalid={errors[variable.key] ? 'true' : undefined} />
						{/if}
						{#if errors[variable.key]}<span class="field-error" role="alert">{errors[variable.key]}</span>{/if}
					</label>
				{/each}
				<div class="row">
					<button type="submit" class="primary" disabled={busy || !name.trim()}>{current ? t('Save') : t('Create')}</button>
					<button type="button" onclick={() => (editing = null)} disabled={busy}>{t('Cancel')}</button>
				</div>
			</form>
		{:else}
			<button onclick={() => edit()}>{t('Add variant')}</button>
		{/if}
		<p class="help">
			{t('Values take effect immediately, also for versions already published and links in use; no new version is needed for that. The change reaches the device as soon as the profile is downloaded again.')}
		</p>
	{/if}
</section>

<style>
	.variable {
		align-items: end;
	}
	.grow {
		flex: 1;
		min-width: 10rem;
	}
	.placeholders {
		margin: 0;
		line-height: 2;
	}
	.variant {
		max-width: 34rem;
		margin-top: 1rem;
	}
	.between {
		justify-content: space-between;
		align-items: center;
	}
</style>
