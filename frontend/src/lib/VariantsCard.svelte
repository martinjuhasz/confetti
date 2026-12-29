<script lang="ts">
	import { ApiError, send, type Profile, type Variable, type Variant } from '#lib';

	interface Props {
		profile: Profile;
		/** Nach jeder Änderung: Stand neu laden. */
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
			failure = e instanceof Error ? e.message : 'Das hat nicht geklappt.';
			return false;
		} finally {
			busy = false;
		}
	}

	// Platzhalter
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
			!confirm(`Mit ${removed.map((v) => `{{${v.key}}}`).join(', ')} verschwinden auch die Werte aller Varianten dafür. Fortfahren?`)
		)
			return;
		if (await run(() => send('PUT', `${base}/variables`, { variables: draft }))) editingVariables = false;
	}

	// Varianten
	/** `0`: neue Variante; sonst die ID der bearbeiteten; `null`: kein Formular offen. */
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
		// Leer gelassene geheime Werte bleiben, wie sie sind.
		const changed = Object.fromEntries(Object.entries(secrets).filter(([, value]) => value !== ''));
		const body = { name, values, secrets: changed };
		const done = await run(() =>
			editing ? send('PUT', `${base}/variants/${editing}`, body) : send('POST', `${base}/variants`, body)
		);
		if (done) editing = null;
	}
	const remove = (variant: Variant) =>
		confirm(`„${variant.name}“ entfernen? Die Links dieser Variante funktionieren danach nicht mehr.`) &&
		run(() => send('DELETE', `${base}/variants/${variant.id}`));
</script>

<section class="card">
	<h2>Varianten</h2>
	<p class="muted">
		Ein Profil in mehreren Ausprägungen, zum Beispiel je Person oder Gerät: Lege Platzhalter fest, schreibe sie
		als <code>{'{{name}}'}</code> in die Felder der Inhalte und gib jeder Variante ihre Werte. Jeder Link gehört dann
		zu einer Variante.
	</p>

	{#if failure}<p class="error" role="alert">{failure}</p>{/if}

	{#if editingVariables}
		<form onsubmit={saveVariables}>
			{#each draft as variable, i (i)}
				<div class="row variable">
					<label>
						<span class="label">Platzhalter</span>
						<input
							type="text"
							bind:value={variable.key}
							placeholder="benutzer"
							maxlength="30"
							autocapitalize="none"
							spellcheck="false"
							aria-invalid={errors[`variables.${i}.key`] ? 'true' : undefined}
						/>
					</label>
					<label class="grow">
						<span class="label">Bezeichnung</span>
						<input type="text" bind:value={variable.label} placeholder="Benutzername" maxlength="60" aria-invalid={errors[`variables.${i}.label`] ? 'true' : undefined} />
					</label>
					<label class="check">
						<input type="checkbox" bind:checked={variable.secret} />
						<span>geheim</span>
					</label>
					<button type="button" onclick={() => draft.splice(i, 1)}>Entfernen</button>
				</div>
				{#each [errors[`variables.${i}.key`], errors[`variables.${i}.label`]] as problem, n (n)}
					{#if problem}<p class="field-error" role="alert">{problem}</p>{/if}
				{/each}
			{/each}
			<p class="help">
				Der Platzhalter besteht aus Kleinbuchstaben, Ziffern und Unterstrich. Geheime Werte werden verschlüsselt
				gespeichert und nie wieder angezeigt.
			</p>
			<div class="row">
				<button type="button" onclick={() => draft.push({ key: '', label: '', secret: false })} disabled={draft.length >= 20}>
					Weiterer Platzhalter
				</button>
				<button type="submit" class="primary" disabled={busy}>Speichern</button>
				<button type="button" onclick={() => (editingVariables = false)} disabled={busy}>Abbrechen</button>
			</div>
		</form>
	{:else}
		<div class="row between">
			<p class="placeholders">
				{#if profile.variables.length === 0}
					<span class="muted">Keine Platzhalter: Es gibt das Profil nur in einer Form.</span>
				{:else}
					{#each profile.variables as variable (variable.key)}
						<span class="tag"><code>{`{{${variable.key}}}`}</code> {variable.label}{variable.secret ? ', geheim' : ''}</span>{' '}
					{/each}
				{/if}
			</p>
			<button onclick={editVariables}>Platzhalter {profile.variables.length ? 'ändern' : 'festlegen'}</button>
		</div>
	{/if}

	{#if profile.variables.length > 0 && !editingVariables}
		{#if profile.variants.length > 0}
			<div class="table-wrap">
				<table>
					<thead>
						<tr><th>Variante</th>{#each profile.variables as variable (variable.key)}<th>{variable.label}</th>{/each}<th></th></tr>
					</thead>
					<tbody>
						{#each profile.variants as variant (variant.id)}
							<tr>
								<td>{variant.name}{#if !variant.complete} <span class="tag warn">Werte fehlen</span>{/if}</td>
								{#each profile.variables as variable (variable.key)}
									<td>
										{#if variable.secret}{variant.secrets.includes(variable.key) ? 'gespeichert' : '–'}{:else}{variant.values[variable.key] ??
												'–'}{/if}
									</td>
								{/each}
								<td class="row">
									<button onclick={() => edit(variant)}>Bearbeiten</button>
									<button class="danger" onclick={() => remove(variant)}>Entfernen</button>
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}

		{#if editing !== null}
			<form class="variant" onsubmit={saveVariant}>
				<h3>{current ? `${current.name} bearbeiten` : 'Neue Variante'}</h3>
				<label class="field">
					<span class="label">Name&nbsp;*</span>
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
								placeholder={current?.secrets.includes(variable.key) ? 'gespeichert – leer lassen, um es zu behalten' : ''}
								aria-invalid={errors[variable.key] ? 'true' : undefined}
							/>
						{:else}
							<input type="text" bind:value={values[variable.key]} autocapitalize="none" spellcheck="false" aria-invalid={errors[variable.key] ? 'true' : undefined} />
						{/if}
						{#if errors[variable.key]}<span class="field-error" role="alert">{errors[variable.key]}</span>{/if}
					</label>
				{/each}
				<div class="row">
					<button type="submit" class="primary" disabled={busy || !name.trim()}>{current ? 'Speichern' : 'Anlegen'}</button>
					<button type="button" onclick={() => (editing = null)} disabled={busy}>Abbrechen</button>
				</div>
			</form>
		{:else}
			<button onclick={() => edit()}>Variante hinzufügen</button>
		{/if}
		<p class="help">
			Werte gelten sofort, auch für schon veröffentlichte Versionen und laufende Links; eine neue Version braucht
			es dafür nicht. Am Gerät kommt die Änderung an, sobald das Profil erneut geladen wird.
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
