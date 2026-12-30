<script lang="ts">
	import { ApiError, send, type Profile, type Variable } from '#lib';
	import { t } from '#lib/i18n.js';

	interface Props {
		profile: Profile;
		/** After every change: reload the state. */
		onchange: () => Promise<void>;
	}
	let { profile, onchange }: Props = $props();
	const uid = $props.id();

	let failure = $state('');
	let busy = $state(false);

	/** Stores the whole list; the service knows no single placeholder. */
	async function store(variables: Variable[]): Promise<boolean> {
		busy = true;
		failure = '';
		try {
			await send('PUT', `/profiles/${profile.id}/variables`, { variables });
			await onchange();
			return true;
		} catch (e) {
			failure = e instanceof ApiError ? (e.fields[0]?.message ?? e.message) : t('That did not work.');
			return false;
		} finally {
			busy = false;
		}
	}

	const usedIn = (key: string) => profile.payloads.filter((p) => p.placeholders.includes(key)).length;

	let fresh = $state<Variable>({ key: '', label: '', secret: false });
	async function add(event: SubmitEvent) {
		event.preventDefault();
		const key = fresh.key.trim().replace(/^\{\{|\}\}$/g, '');
		if (await store([...profile.variables, { ...fresh, key, label: fresh.label.trim() || key }])) {
			fresh = { key: '', label: '', secret: false };
		}
	}

	/** Key of the placeholder whose form is open. The key itself stays: the fields of the payloads refer to it. */
	let editing = $state<string | null>(null);
	let draft = $state({ label: '', secret: false });
	function edit(variable: Variable) {
		editing = variable.key;
		draft = { label: variable.label, secret: variable.secret };
		failure = '';
	}
	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (await store(profile.variables.map((v) => (v.key === editing ? { ...v, ...draft } : v)))) editing = null;
	}
	async function remove(variable: Variable) {
		const question =
			profile.variants.length > 0
				? t('Removing {placeholders} also removes the values of all variants for it. Continue?', { placeholders: `{{${variable.key}}}` })
				: t('Remove the placeholder {placeholder}?', { placeholder: `{{${variable.key}}}` });
		if (!confirm(question)) return;
		if (await store(profile.variables.filter((v) => v.key !== variable.key))) editing = null;
	}
</script>

<aside class="card" aria-labelledby="{uid}-title">
	<h2 id="{uid}-title">{t('Placeholders')}</h2>
	<p class="lede">
		{t('Define here what every variant brings along, and write the placeholder with double braces into any field.')}
	</p>

	{#if profile.variables.length > 0}
		<ul>
			{#each profile.variables as variable (variable.key)}
				{const count = $derived(usedIn(variable.key))}
				<li>
					<span class="line">
						<span class="ph">{`{{${variable.key}}}`}</span>
						{#if editing !== variable.key}
							<button type="button" class="link" aria-label={t('Change {label}', { label: variable.label })} onclick={() => edit(variable)}>
								{t('Change')}
							</button>
						{/if}
					</span>
					{#if editing === variable.key}
						<form onsubmit={save}>
							<label class="field">
								<span class="label">{t('Label')}</span>
								<input type="text" bind:value={draft.label} maxlength="60" required />
							</label>
							<label class="check"><input type="checkbox" bind:checked={draft.secret} />{t('secret, for example a password')}</label>
							<div class="row">
								<button type="submit" class="small primary" disabled={busy}>{t('Save')}</button>
								<button type="button" class="small" onclick={() => (editing = null)} disabled={busy}>{t('Cancel')}</button>
								<button type="button" class="link danger" onclick={() => remove(variable)} disabled={busy}>{t('Remove')}</button>
							</div>
						</form>
					{:else}
						<span>{variable.secret ? t('{label} · secret', { label: variable.label }) : variable.label}</span>
						<span class={['use', { unused: count === 0 }]}>
							{count === 0 ? t('not used yet') : count === 1 ? t('used in 1 payload') : t('used in {count} payloads', { count })}
						</span>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}

	{#if failure}<p class="field-error" role="alert">{failure}</p>{/if}

	{#if profile.variables.length < 20}
		<form class="new" onsubmit={add}>
			<h3>{t('New placeholder')}</h3>
			<label class="field">
				<span class="label">{t('Name')}</span>
				<input type="text" bind:value={fresh.key} placeholder={t('user')} maxlength="30" autocapitalize="none" spellcheck="false" required />
				<span class="help">{t('Lowercase letters, digits and underscores.')}</span>
			</label>
			<label class="field">
				<span class="label">{t('Label')}</span>
				<input type="text" bind:value={fresh.label} placeholder={t('User name')} maxlength="60" />
			</label>
			<label class="check"><input type="checkbox" bind:checked={fresh.secret} />{t('secret, for example a password')}</label>
			<button type="submit" disabled={busy || !fresh.key.trim()}>{t('Create')}</button>
		</form>
	{/if}
</aside>

<style>
	aside {
		gap: 8px;
	}
	ul {
		margin: 6px 0 0;
		padding: 0;
		list-style: none;
		border-top: 1px solid var(--line-soft);
	}
	li {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 10px 0;
		border-bottom: 1px solid var(--line-soft);
		font-size: 14px;
	}
	.line {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
		min-height: 44px;
	}
	.ph {
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.use {
		font-size: 13px;
		color: var(--muted);
	}
	.use.unused {
		color: var(--warn);
		font-weight: 500;
	}
	form {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.new {
		padding-top: 14px;
	}
	.label {
		font-size: 13px;
	}
</style>
