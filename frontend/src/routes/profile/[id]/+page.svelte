<script lang="ts">
	import { untrack } from 'svelte';
	import { goto, invalidateAll } from '$app/navigation';
	import { formatTime, profileStatus, send, api, type Diff, type PayloadBody, type Profile } from '#lib';
	import PayloadForm from '#lib/PayloadForm.svelte';
	import LinksCard from '#lib/LinksCard.svelte';
	import GrantsCard from '#lib/GrantsCard.svelte';
	import VariantsCard from '#lib/VariantsCard.svelte';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const profile = $derived(data.profile);
	const base = $derived(`/profiles/${profile?.id}`);
	const kindOf = (id: string) => data.kinds.find((k) => k.id === id);
	/** Arten nach Gruppe, in der Reihenfolge ihres ersten Auftretens. */
	const categories = $derived([...Map.groupBy(data.kinds, (k) => k.category)]);

	let notice = $state('');
	let failure = $state('');

	/** Führt eine Änderung aus, lädt den Stand neu und zeigt Erfolg oder Fehler an. */
	async function act(work: () => Promise<unknown>, done = '') {
		failure = '';
		notice = '';
		try {
			await work();
			await invalidateAll();
			notice = done;
		} catch (e) {
			failure = e instanceof Error ? e.message : 'Das hat nicht geklappt.';
		}
	}

	// Allgemeine Angaben
	const meta = () => ({
		name: profile?.name ?? '',
		description: profile?.description ?? '',
		organization: profile?.organization ?? '',
		removal_date: profile?.removal_date ?? '',
		consent_text: profile?.consent_text ?? ''
	});
	let form = $state(meta());
	// Beim Wechsel auf ein anderes Profil (zum Beispiel nach dem Duplizieren) die Eingaben neu füllen.
	// Nur die ID beobachten: Nach jeder Änderung kommt ein neues Objekt, das soll nichts zurücksetzen.
	const profileId = $derived(profile?.id);
	$effect(() => {
		void profileId;
		untrack(() => {
			form = meta();
			editing = null;
			adding = '';
			preview = null;
			diff = null;
			person = '';
		});
	});
	const tomorrow = new Date(Date.now() + 86_400_000).toISOString().slice(0, 10);
	const metaChanged = $derived(JSON.stringify(form) !== JSON.stringify(meta()));
	const saveMeta = (event: SubmitEvent) => {
		event.preventDefault();
		return act(async () => {
			await send('PUT', base, form);
			await invalidateAll();
			form = meta();
		}, 'Gespeichert.');
	};

	// Inhalte
	let editing = $state<number | null>(null);
	let adding = $state('');
	let newKind = $state('mail');

	async function savePayload(body: PayloadBody, id?: number) {
		// Fehler je Feld zeigt das Formular selbst an; deshalb hier nicht abfangen.
		await (id === undefined ? send('POST', `${base}/payloads`, body) : send('PUT', `${base}/payloads/${id}`, body));
		await invalidateAll();
		editing = null;
		adding = '';
		failure = '';
		notice = 'Gespeichert.';
	}
	const removePayload = (id: number, title: string) =>
		confirm(`„${title}“ aus dem Entwurf entfernen?`) && act(() => send('DELETE', `${base}/payloads/${id}`));

	// Veröffentlichen und Versionen
	let note = $state('');
	const canPublish = $derived(!!profile && profile.payload_count > 0 && (profile.draft_dirty || profile.latest_version === null));
	const publish = () =>
		act(async () => {
			await send('POST', `${base}/publish`, { note });
			note = '';
		}, 'Veröffentlicht.');

	let preview = $state<{ title: string; xml: string } | null>(null);
	const showPreview = (title: string, path: string) =>
		act(async () => {
			preview = { title, xml: (await api<{ xml: string }>(path)).xml };
		});

	// Vergleich zweier Stände; ohne `to` der Entwurf gegen die neueste Version.
	let diff = $state<(Diff & { title: string }) | null>(null);
	const showDiff = (to?: number) =>
		act(async () => {
			const result = await api<Diff>(`${base}/diff${to === undefined ? '' : `?to=${to}`}`);
			const newer = to === undefined ? 'Entwurf' : `Version ${to}`;
			diff = { ...result, title: result.from === null ? `${newer}: alles neu` : `${newer} gegenüber Version ${result.from}` };
			preview = null;
		});
	const changeWord = { added: 'neu', removed: 'entfernt', changed: 'geändert' } as const;

	// Laden je Person, wenn das Profil Platzhalter hat.
	let person = $state<number | ''>('');
	const perPerson = $derived((profile?.variables.length ?? 0) > 0);
	const downloadQuery = $derived(perPerson && person !== '' ? `?variant=${person}` : '');

	// Profil als Ganzes
	const duplicate = () =>
		act(async () => {
			const copy = await send<Profile>('POST', `${base}/duplicate`);
			await goto(`/profile/${copy.id}`);
		});
	const setArchived = (archived: boolean) => act(() => send('POST', `${base}/archive`, { archived }));
	const remove = () =>
		confirm('Dieses Profil endgültig löschen?') &&
		act(async () => {
			await send('DELETE', base);
			await goto('/');
		});
</script>

<p><a href="/">← Alle Profile</a></p>

{#if !profile}
	<p class="card" role="alert">{data.problem}</p>
{:else}
	{const status = $derived(profileStatus(profile))}
	<div class="head">
		<h1>{profile.name}</h1>
		<span class={['tag', status.tone]}>{status.text}</span>
		{#if profile.archived}<span class="tag">archiviert</span>{/if}
	</div>

	{#if failure}<p class="card error" role="alert">{failure}</p>{/if}
	{#if notice}<p class="muted" role="status">{notice}</p>{/if}

	<section class="card">
		<h2>Veröffentlichen</h2>
		<p class="muted">
			{#if profile.payload_count === 0}
				Füge zuerst mindestens einen Inhalt hinzu.
			{:else if profile.latest_version === null}
				Der Entwurf wurde noch nie veröffentlicht. Erst eine Version lässt sich auf ein Gerät laden.
			{:else if profile.draft_dirty}
				Der Entwurf weicht von Version {profile.latest_version} ab. Veröffentlichen erzeugt Version
				{profile.latest_version + 1}; sie ersetzt am Gerät die alte.
			{:else}
				Version {profile.latest_version} entspricht dem Entwurf.
			{/if}
		</p>
		<div class="row">
			<input class="note" type="text" bind:value={note} placeholder="Notiz zur Version (optional)" maxlength="500" disabled={!canPublish} />
			<button class="primary" onclick={publish} disabled={!canPublish}>Veröffentlichen</button>
			<button onclick={() => showPreview('Vorschau des Entwurfs', `${base}/preview`)} disabled={profile.payload_count === 0}>
				Vorschau
			</button>
			{#if profile.latest_version !== null && profile.draft_dirty}
				<button onclick={() => showDiff()}>Was ist anders?</button>
			{/if}
		</div>
	</section>

	<section class="card">
		<h2>Inhalte</h2>
		{#if profile.payloads.length === 0 && !adding}
			<p class="muted">Noch keine Inhalte.</p>
		{/if}
		<ul class="payloads">
			{#each profile.payloads as payload (payload.id)}
				{const kind = $derived(kindOf(payload.kind))}
				<li>
					<div class="row between">
						<span>
							<strong>{payload.title}</strong>
							{#if payload.secrets.length}<span class="tag">Passwort gespeichert</span>{/if}
						</span>
						{#if editing !== payload.id}
							<span class="row">
								<button onclick={() => ((editing = payload.id), (adding = ''))} disabled={!kind}>Bearbeiten</button>
								<button class="danger" onclick={() => removePayload(payload.id, payload.title)}>Entfernen</button>
							</span>
						{/if}
					</div>
					{#if editing === payload.id && kind}
						<div class="editor">
							<PayloadForm {kind} {payload} siblings={profile.payloads} variables={profile.variables} onsave={(body) => savePayload(body, payload.id)} oncancel={() => (editing = null)} />
						</div>
					{/if}
				</li>
			{/each}
		</ul>

		{#if adding}
			{const kind = $derived(kindOf(adding))}
			{#if kind}
				<div class="editor">
					<h3 class="plain">{kind.label} hinzufügen</h3>
					{#key adding}
						<PayloadForm {kind} siblings={profile.payloads} variables={profile.variables} onsave={(body) => savePayload(body)} oncancel={() => (adding = '')} />
					{/key}
				</div>
			{/if}
		{:else}
			<div class="row add">
				<label for="new-kind">Hinzufügen:</label>
				<select id="new-kind" bind:value={newKind}>
					{#each categories as [category, kinds] (category)}
						<optgroup label={category}>
							{#each kinds as kind (kind.id)}<option value={kind.id}>{kind.label}</option>{/each}
						</optgroup>
					{/each}
				</select>
				<button onclick={() => ((adding = newKind), (editing = null))}>Weiter</button>
			</div>
		{/if}
	</section>

	<VariantsCard {profile} onchange={invalidateAll} />

	<section class="card">
		<h2>Versionen</h2>
		{#if profile.versions.length === 0}
			<p class="muted">Noch keine Version veröffentlicht.</p>
		{:else}
			<p class="muted">
				Die geladene Datei enthält die Passwörter im Klartext. Auf dem iPhone in Safari öffnen, dann in den
				Einstellungen installieren.
			</p>
			{#if perPerson}
				<label class="row person">
					<span>Laden für</span>
					<select bind:value={person}>
						<option value="">Person wählen</option>
						{#each profile.variants as variant (variant.id)}
							<option value={variant.id} disabled={!variant.complete}>{variant.name}{variant.complete ? '' : ' (Werte fehlen)'}</option>
						{/each}
					</select>
				</label>
			{/if}
			<div class="table-wrap">
				<table>
					<thead>
						<tr><th>Version</th><th>Veröffentlicht</th><th>Von</th><th>Notiz</th><th></th></tr>
					</thead>
					<tbody>
						{#each profile.versions as version (version.number)}
							<tr>
								<td>{version.number}</td>
								<td>{formatTime(version.published_at)}</td>
								<td>{version.published_by ?? '–'}</td>
								<td>{version.note || '–'}</td>
								<td class="row">
									{#if perPerson && person === ''}
										<button disabled title="Erst oben eine Person wählen">Laden</button>
									{:else}
										<a class="btn" href={`/api${base}/versions/${version.number}/download${downloadQuery}`} download>Laden</a>
									{/if}
									<button onclick={() => showPreview(`Vorschau von Version ${version.number}`, `${base}/versions/${version.number}/preview`)}>
										Vorschau
									</button>
									<button onclick={() => showDiff(version.number)}>Änderungen</button>
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>

	{#if diff}
		<section class="card">
			<div class="row between">
				<h2>{diff.title}</h2>
				<button onclick={() => (diff = null)}>Schließen</button>
			</div>
			{#if diff.changes.length === 0}
				<p class="muted">Kein Unterschied.</p>
			{/if}
			{#each diff.changes as change (change.title + change.change)}
				<h3 class="plain">{change.title} <span class={['tag', { ok: change.change === 'added', warn: change.change === 'removed' }]}>{changeWord[change.change]}</span></h3>
				{#if change.lines.length}
					<div class="table-wrap">
						<table class="diff">
							<thead><tr><th>Angabe</th><th>Vorher</th><th>Jetzt</th></tr></thead>
							<tbody>
								{#each change.lines as line (line.label)}
									<tr><td>{line.label}</td><td>{line.before ?? '–'}</td><td>{line.after ?? '–'}</td></tr>
								{/each}
							</tbody>
						</table>
					</div>
				{/if}
			{/each}
			<p class="help">Passwörter und andere geheime Inhalte erscheinen hier nie, nur dass sie sich geändert haben.</p>
		</section>
	{/if}

	{#if preview}
		<section class="card preview">
			<div class="row between">
				<h2>{preview.title}</h2>
				<button onclick={() => (preview = null)}>Schließen</button>
			</div>
			<p class="muted">Passwörter sind geschwärzt, Dateien nur benannt.</p>
			<pre>{preview.xml}</pre>
		</section>
	{/if}

	<LinksCard profileId={profile.id} published={profile.latest_version !== null} {perPerson} variants={profile.variants} />
	<GrantsCard profileId={profile.id} {perPerson} variants={profile.variants} />

	<section class="card">
		<h2>Allgemein</h2>
		<form onsubmit={saveMeta} class="meta">
			<label class="field">
				<span class="label">Name&nbsp;*</span>
				<input type="text" bind:value={form.name} maxlength="100" required />
				<span class="help">So heißt das Profil in den Einstellungen des Geräts.</span>
			</label>
			<label class="field">
				<span class="label">Beschreibung</span>
				<textarea rows="2" bind:value={form.description} maxlength="1000"></textarea>
				<span class="help">Am Gerät sichtbar; Version und Datum hängt das Portal selbst an.</span>
			</label>
			<label class="field">
				<span class="label">Organisation</span>
				<input type="text" bind:value={form.organization} maxlength="100" />
			</label>
			<label class="field">
				<span class="label">Hinweis vor der Installation</span>
				<textarea rows="2" bind:value={form.consent_text} maxlength="2000"></textarea>
				<span class="help">Das Gerät zeigt den Text an und lässt ihn bestätigen, bevor es das Profil installiert.</span>
			</label>
			<label class="field">
				<span class="label">Von selbst entfernen am</span>
				<input type="date" bind:value={form.removal_date} min={tomorrow} />
				<span class="help">An diesem Tag löscht das Gerät das Profil samt Konten und Einstellungen. Leer lassen, damit es bleibt.</span>
			</label>
			<label class="field">
				<span class="label">Bezeichner</span>
				<input type="text" value={profile.identifier} readonly />
				<span class="help">Bleibt für immer gleich, damit eine neue Version die alte am Gerät ersetzt.</span>
			</label>
			<button type="submit" class="primary" disabled={!metaChanged || !form.name.trim()}>Speichern</button>
		</form>
	</section>

	<section class="card">
		<h2>Profil</h2>
		<div class="row">
			<button onclick={duplicate}>Duplizieren</button>
			{#if profile.archived}
				<button onclick={() => setArchived(false)}>Wiederherstellen</button>
			{:else}
				<button onclick={() => setArchived(true)}>Archivieren</button>
			{/if}
			{#if profile.versions.length === 0}
				<button class="danger" onclick={remove}>Löschen</button>
			{/if}
		</div>
		<p class="help"><a href={`/protokoll?profil=${profile.id}`}>Protokoll dieses Profils ansehen</a></p>
		<p class="help">
			Duplizieren kopiert den Entwurf samt Passwörtern in ein eigenständiges Profil.
			{#if profile.versions.length > 0}Ein veröffentlichtes Profil lässt sich archivieren, aber nicht löschen.{/if}
		</p>
	</section>
{/if}

<style>
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.6rem;
		margin-bottom: 1rem;
	}
	.head h1 {
		margin: 0;
	}
	.note {
		flex: 1;
		min-width: 12rem;
	}
	.person {
		align-items: center;
		margin-bottom: 0.75rem;
	}
	.person select {
		width: auto;
	}
	.diff td {
		vertical-align: top;
		overflow-wrap: anywhere;
	}
	.between {
		justify-content: space-between;
	}
	.payloads {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.payloads li {
		padding: 0.6rem 0;
		border-bottom: 1px solid var(--border);
	}
	.editor {
		margin-top: 0.75rem;
		padding: 1rem;
		border: 1px solid var(--border);
		border-radius: 8px;
		background: var(--bg);
	}
	.editor :global(input),
	.editor :global(select) {
		background: var(--surface);
	}
	h3.plain {
		margin-top: 0;
		padding-top: 0;
		border-top: none;
	}
	.add {
		margin-top: 0.9rem;
	}
	.add select {
		width: auto;
	}
	.meta {
		max-width: 34rem;
	}
	pre {
		margin: 0;
		padding: 0.75rem;
		overflow-x: auto;
		background: var(--bg);
		border: 1px solid var(--border);
		border-radius: 8px;
		font-size: 0.8rem;
		tab-size: 2;
	}
	td.row {
		flex-wrap: nowrap;
	}
</style>
