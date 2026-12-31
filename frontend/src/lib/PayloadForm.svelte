<script lang="ts">
	import { ApiError, readFile, send, type FetchedIcon, type FieldSpec, type KindSpec, type Payload, type PayloadBody, type StoredFile } from '#lib';
	import { t } from '#lib/i18n.js';
	import Icon from '#lib/ui/Icon.svelte';

	interface Props {
		kind: KindSpec;
		/** Existing payload when editing; absent when adding. */
		payload?: Payload;
		/** All payloads of the profile; a reference picks from them (for example a Wi-Fi network its certificate). */
		siblings?: Payload[];
		onsave: (body: PayloadBody) => Promise<void>;
		/** Discards a payload that was not saved yet. */
		oncancel?: () => void;
		/** Removes the stored payload. */
		onremove?: () => void;
		/** Tells whether the form holds changes that are not saved. */
		ondirty?: (dirty: boolean) => void;
	}
	let { kind, payload, siblings = [], onsave, oncancel, onremove, ondirty }: Props = $props();
	const uid = $props.id();

	type Values = Record<string, string | number | boolean | StoredFile | null | undefined>;

	function initialValues(): Values {
		const values: Values = {};
		for (const field of kind.fields) {
			const value = payload ? payload.fields[field.key] : (field.default ?? undefined);
			// Lists appear in the form as text, one entry per line.
			values[field.key] = Array.isArray(value) ? value.join('\n') : field.input.type === 'ref' ? (value ?? '') : value;
		}
		return values;
	}
	const stored = (key: string) => payload?.secrets.includes(key) ?? false;

	let values = $state(initialValues());
	/** Newly entered passwords and newly chosen secret files. */
	let secrets = $state<Record<string, string | StoredFile>>({});
	let remove = $state<Record<string, boolean>>({});
	let errors = $state<Record<string, string>>({});
	let message = $state('');
	let saving = $state(false);
	/** Key of the file field that is being fetched. */
	let fetching = $state<string | null>(null);
	/** Size and origin of files fetched since the form was opened. */
	let origins = $state<Record<string, string>>({});

	const untouched = JSON.stringify(initialValues());
	const dirty = $derived(
		JSON.stringify(values) !== untouched || Object.values(secrets).some(Boolean) || Object.values(remove).some(Boolean)
	);
	$effect(() => ondirty?.(dirty));

	/** The fields in the sections their subheadings open, either the usual or the advanced ones. */
	type Section = { title: string | null; fields: FieldSpec[] };
	function sectionsOf(advanced: boolean): Section[] {
		const out: Section[] = [];
		for (const field of kind.fields) {
			if (field.group || out.length === 0) out.push({ title: field.group, fields: [] });
			if (field.advanced === advanced) out[out.length - 1].fields.push(field);
		}
		return out;
	}
	const usual = $derived(sectionsOf(false));
	const advanced = $derived(sectionsOf(true));
	let advancedOpen = $state(false);

	/** Whether a field holds something else than a new payload would. */
	function changed(field: FieldSpec): boolean {
		if (secrets[field.key] || (stored(field.key) && !remove[field.key])) return true;
		const value = values[field.key] ?? '';
		return value !== '' && value !== (field.default ?? '');
	}
	/** Shown while “Advanced” is closed, so that nothing in there goes unnoticed. */
	const advancedCount = $derived(kind.fields.filter((f) => f.advanced && visible(f) && changed(f)).length);
	/** Fields that need the full width of the form. */
	const wide = (field: FieldSpec) =>
		field.multiline || field.input.type === 'list' || field.input.type === 'bool' || field.input.type === 'file';

	function visible(field: FieldSpec): boolean {
		if (!field.show_if) return true;
		const [other, allowed] = field.show_if;
		return allowed.includes(String(values[other] ?? ''));
	}

	async function pick(field: FieldSpec, event: Event) {
		const input = event.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		if (!file || field.input.type !== 'file') return;
		if (file.size > field.input.max_bytes) {
			errors[field.key] = t('The file is larger than {size} kB.', { size: Math.round(field.input.max_bytes / 1024) });
			input.value = '';
			return;
		}
		delete errors[field.key];
		delete origins[field.key];
		const read = await readFile(file);
		if (field.input.secret) secrets[field.key] = read;
		else values[field.key] = read;
	}

	function isWebAddress(value: unknown): boolean {
		return typeof value === 'string' && /^https?:\/\//i.test(value.trim()) && URL.canParse(value.trim());
	}

	/** Takes over the icon of the website named in another field. A failure leaves the current file alone. */
	async function fetchIcon(field: FieldSpec, from: string) {
		fetching = field.key;
		delete errors[field.key];
		try {
			const icon = await send<FetchedIcon>('POST', '/web-clip-icon', { url: values[from] });
			values[field.key] = { name: icon.name, data: icon.data };
			origins[field.key] = t('{width} × {height} pixels, from {host}', {
				width: icon.width,
				height: icon.height,
				host: new URL(icon.source).host
			});
		} catch (e) {
			const problem = e instanceof ApiError ? e.fields[0]?.message : undefined;
			errors[field.key] = problem ?? (e instanceof ApiError ? e.message : t('The icon could not be fetched.'));
		} finally {
			fetching = null;
		}
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		const body: PayloadBody = { kind: kind.id, fields: {}, secrets: {} };
		for (const field of kind.fields) {
			if (!visible(field)) continue;
			const type = field.input.type;
			const secret = type === 'secret' || (field.input.type === 'file' && field.input.secret);
			if (secret) {
				if (remove[field.key]) body.secrets[field.key] = null;
				else if (secrets[field.key]) body.secrets[field.key] = secrets[field.key];
				// The file name of a stored secret file travels along in the ordinary fields.
				if (type === 'file' && values[field.key]) body.fields[field.key] = values[field.key];
			} else {
				const value = values[field.key];
				if (type === 'list') {
					body.fields[field.key] = String(value ?? '')
						.split('\n')
						.map((line) => line.trim())
						.filter(Boolean);
				} else body.fields[field.key] = value === '' || value === undefined ? null : value;
			}
		}
		// What the service itself keeps on a payload (the kind of a raw payload) travels along unchanged.
		for (const [key, value] of Object.entries(payload?.fields ?? {})) {
			if (!kind.fields.some((f) => f.key === key)) body.fields[key] = value;
		}
		saving = true;
		errors = {};
		message = '';
		try {
			await onsave(body);
		} catch (e) {
			if (e instanceof ApiError && e.fields.length) {
				errors = Object.fromEntries(e.fields.map((f) => [f.field, f.message]));
				// A complaint about a folded field would otherwise stay invisible.
				if (kind.fields.some((f) => f.advanced && errors[f.key])) advancedOpen = true;
			}
			message = e instanceof Error ? e.message : t('Saving failed.');
		} finally {
			saving = false;
		}
	}

	const candidates = (kinds: string[]) => siblings.filter((p) => kinds.includes(p.kind) && p.id !== payload?.id);

	const fileSize = (file: StoredFile) => (file.data ? `${Math.ceil((file.data.length * 3) / 4 / 1024)} kB` : '');
</script>

{#snippet fieldsets(sections: Section[])}
	{#each sections as section, n (n)}
		{#if section.fields.some(visible)}
			<fieldset>
				{#if section.title}<legend>{section.title}</legend>{/if}
				<div class="fields">
					{#each section.fields as field (field.key)}
						{const input = $derived(field.input)}
						{const id = $derived(`${uid}-${field.key}`)}
						{const invalid = $derived(errors[field.key] ? 'true' : undefined)}
						{#if visible(field)}
							{#if input.type === 'bool'}
								<label class="check wide">
									<input type="checkbox" bind:checked={values[field.key] as boolean} />
									<span>{field.label}{#if field.help}<span class="help">{field.help}</span>{/if}</span>
								</label>
							{:else}
								<div class={['field', { wide: wide(field) }]}>
									<label class="label" for={id}>{field.label}{#if field.required}&nbsp;*{/if}</label>
									{#if input.type === 'select'}
										<select {id} bind:value={values[field.key]} aria-invalid={invalid}>
											{#each input.options as [value, label] (value)}<option {value}>{label}</option>{/each}
										</select>
									{:else if input.type === 'number'}
										<input {id} type="number" min={input.min} max={input.max} bind:value={values[field.key]} aria-invalid={invalid} />
									{:else if input.type === 'ref'}
										{const options = $derived(candidates(input.kinds))}
										<select {id} bind:value={values[field.key]} aria-invalid={invalid}>
											<option value="">{options.length ? t('None') : t('None available')}</option>
											{#each options as option (option.uuid)}<option value={option.uuid}>{option.title}</option>{/each}
										</select>
									{:else if input.type === 'list'}
										<textarea {id} rows="3" autocapitalize="none" spellcheck="false" bind:value={values[field.key]} aria-invalid={invalid}></textarea>
									{:else if input.type === 'secret' && field.multiline}
										<textarea
											{id}
											rows="8"
											class="mono"
											autocomplete="off"
											autocapitalize="none"
											spellcheck="false"
											bind:value={secrets[field.key] as string}
											disabled={remove[field.key]}
											placeholder={stored(field.key) ? t('stored – leave empty to keep it') : ''}
											aria-invalid={invalid}
										></textarea>
									{:else if input.type === 'secret'}
										<input
											{id}
											type="password"
											autocomplete="new-password"
											bind:value={secrets[field.key] as string}
											disabled={remove[field.key]}
											placeholder={stored(field.key) ? t('stored – leave empty to keep it') : ''}
											aria-invalid={invalid}
										/>
									{:else if input.type === 'file'}
										{const current = $derived((input.secret ? (secrets[field.key] ?? values[field.key]) : values[field.key]) as StoredFile | undefined)}
										<input {id} type="file" accept={input.accept} onchange={(e) => pick(field, e)} aria-invalid={invalid} disabled={fetching === field.key} />
										{#if field.fetch_from}
											{const from = $derived(field.fetch_from)}
											<button
												type="button"
												class="small fetch"
												disabled={fetching !== null || saving || !isWebAddress(values[from])}
												onclick={() => fetchIcon(field, from)}
											>
												{fetching === field.key ? t('Fetching icon …') : t('Fetch icon from URL')}
											</button>
										{/if}
										{#if current}
											<span class="help file">
												{#if input.format === 'png' && current.data}
													<img src={`data:image/png;base64,${current.data}`} alt="" width="32" height="32" />
												{/if}
												{input.secret && !secrets[field.key]
													? t('Stored: {name}', { name: current.name })
													: t('Selected: {name}', { name: current.name })}
												{fileSize(current)}
												{#if origins[field.key]}<span>({origins[field.key]})</span>{/if}
												{#if !input.secret && !field.required}
													<button type="button" class="link" onclick={() => {
														values[field.key] = undefined;
														delete origins[field.key];
													}}>{t('remove')}</button>
												{/if}
											</span>
										{/if}
									{:else}
										<input
											{id}
											type="text"
											inputmode={input.format === 'email' ? 'email' : input.format === 'plain' ? undefined : 'url'}
											autocapitalize={input.format === 'plain' ? undefined : 'none'}
											spellcheck={input.format === 'plain' ? undefined : false}
											bind:value={values[field.key]}
											aria-invalid={invalid}
										/>
									{/if}
									{#if errors[field.key]}<span class="field-error" role="alert">{errors[field.key]}</span>{/if}
									{#if field.help}<span class="help">{field.help}</span>{/if}
									{#if input.type === 'secret' && stored(field.key)}
										<label class="check">
											<input type="checkbox" bind:checked={remove[field.key]} />
											<span>{field.multiline ? t('Remove stored content') : t('Remove stored password')}</span>
										</label>
									{/if}
								</div>
							{/if}
						{/if}
					{/each}
				</div>
			</fieldset>
		{/if}
	{/each}
{/snippet}

<form onsubmit={submit} novalidate>
	{#if kind.notice}<p class="lede">{kind.notice}</p>{/if}

	{@render fieldsets(usual)}
	{#if advanced.some((section) => section.fields.some(visible))}
		<details bind:open={advancedOpen}>
			<summary>
				<span>{t('Advanced')}</span>
				{#if advancedCount}<span class="pill">{advancedCount === 1 ? t('1 changed') : t('{count} changed', { count: advancedCount })}</span>{/if}
				<Icon name={advancedOpen ? 'up' : 'down'} stroke={2} />
			</summary>
			<div class="advanced">{@render fieldsets(advanced)}</div>
		</details>
	{/if}

	{#if message}<p class="alert" role="alert">{message}</p>{/if}
	<div class="actions">
		<span class="row">
			<button type="submit" class="primary" disabled={saving || fetching !== null}>{t('Save payload')}</button>
			{#if oncancel}<button type="button" onclick={oncancel} disabled={saving}>{t('Discard')}</button>{/if}
		</span>
		{#if onremove}<button type="button" class="link danger" onclick={onremove} disabled={saving}>{t('Remove payload')}</button>{/if}
	</div>
</form>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: 22px;
	}
	details {
		border: 1px solid var(--line);
		border-radius: 14px;
	}
	summary {
		display: flex;
		align-items: center;
		gap: 10px;
		min-height: 48px;
		padding: 0 16px;
		border-radius: 14px;
		font-weight: 600;
		cursor: pointer;
		list-style: none;
	}
	summary::-webkit-details-marker {
		display: none;
	}
	summary > span:first-child {
		margin-right: auto;
	}
	.advanced {
		display: flex;
		flex-direction: column;
		gap: 22px;
		padding: 8px 16px 18px;
	}
	fieldset {
		display: flex;
		flex-direction: column;
		gap: 12px;
		min-width: 0;
		margin: 0;
		padding: 0;
		border: 0;
	}
	legend {
		padding: 0;
		margin-bottom: 12px;
		font-size: 13px;
		font-weight: 600;
		letter-spacing: 0.04em;
		text-transform: uppercase;
		color: var(--muted);
	}
	.fields {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(220px, 100%), 1fr));
		gap: 16px;
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: 6px;
		min-width: 0;
	}
	.wide {
		grid-column: 1 / -1;
	}
	.check {
		align-items: flex-start;
		padding-top: 4px;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
	}
	.fetch {
		align-self: flex-start;
	}
	.file {
		flex-wrap: wrap;
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.mono {
		font-family: var(--mono);
		font-size: 13px;
	}
	.file img {
		border-radius: 6px;
		border: 1px solid var(--line);
	}
</style>
