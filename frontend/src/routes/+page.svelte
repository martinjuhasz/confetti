<script lang="ts">
	import { goto } from '$app/navigation';
	import { invalidateAll } from '$app/navigation';
	import { formatTime, profileStatus, readFile, send, type ImportResult, type Profile } from '#lib';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	let showArchived = $state(false);
	const archivedCount = $derived(data.profiles.filter((p) => p.archived).length);
	const shown = $derived(data.profiles.filter((p) => showArchived || !p.archived));

	let name = $state('');
	let creating = $state(false);
	let error = $state('');
	async function create(event: SubmitEvent) {
		event.preventDefault();
		creating = true;
		error = '';
		try {
			const profile = await send<Profile>('POST', '/profiles', { name });
			await goto(`/profile/${profile.id}`);
		} catch (e) {
			error = e instanceof Error ? e.message : 'Anlegen fehlgeschlagen.';
			creating = false;
		}
	}

	let imported = $state<ImportResult | null>(null);
	let importError = $state('');
	let importing = $state(false);
	async function importFile(event: Event) {
		const input = event.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		if (!file) return;
		importing = true;
		importError = '';
		imported = null;
		try {
			if (file.size > 1_400_000) throw new Error('Die Datei ist größer als 1,4 MB.');
			imported = await send<ImportResult>('POST', '/profiles/import', { file: await readFile(file) });
			await invalidateAll();
		} catch (e) {
			importError = e instanceof Error ? e.message : 'Import fehlgeschlagen.';
		} finally {
			importing = false;
			input.value = '';
		}
	}
</script>

<h1>Profile</h1>

	<p class="muted">
		Ein Profil bündelt Konten und Einstellungen für ein Gerät. Bearbeitet wird der Entwurf; erst eine
		veröffentlichte Version lässt sich laden.
	</p>

	<form class="card row" onsubmit={create}>
		<label class="grow">
			<span class="visually-hidden">Name des neuen Profils</span>
			<input type="text" bind:value={name} placeholder="Name des neuen Profils" maxlength="100" required />
		</label>
		<button type="submit" class="primary" disabled={creating || !name.trim()}>Profil anlegen</button>
		{#if error}<p class="error" role="alert">{error}</p>{/if}
	</form>

	<section class="card">
		<div class="row import">
			<label class="btn">
				{importing ? 'Importiere …' : 'Vorhandenes Profil importieren'}
				<input class="visually-hidden" type="file" accept=".mobileconfig,application/x-apple-aspen-config" onchange={importFile} disabled={importing} />
			</label>
			<span class="help">Eine <code>.mobileconfig</code>-Datei, zum Beispiel aus dem Apple Configurator. Sie wird als Entwurf übernommen.</span>
		</div>
		{#if importError}<p class="error" role="alert">{importError}</p>{/if}
		{#if imported}
			{const raw = $derived(imported.imported.filter((i) => i.mode === 'raw').length)}
			<div class="imported" role="status">
				<strong>„{imported.profile.name}“ ist importiert.</strong>
				<ul>
					{#each imported.imported as item, i (i)}
						<li>{item.title}{#if item.mode === 'raw'} <span class="tag">unverändert als XML</span>{/if}</li>
					{/each}
				</ul>
				{#if raw > 0}
					<p class="muted">
						{raw === 1 ? 'Ein Inhalt passt' : `${raw} Inhalte passen`} in kein Formular und
						{raw === 1 ? 'bleibt' : 'bleiben'} deshalb unverändert als XML erhalten. Verloren geht dabei nichts.
					</p>
				{/if}
				<p class="muted">
					{#if imported.kept_identity}
						Kennung und UUID stammen aus der Datei: Eine Version aus Mopo ersetzt am Gerät das bisherige Profil.
					{:else}
						Die Kennung der Datei ist hier schon vergeben. Das Profil hat eine eigene bekommen und liegt am Gerät
						neben dem bisherigen.
					{/if}
				</p>
				<a class="btn" href={`/profile/${imported.profile.id}`}>Zum Profil</a>
			</div>
		{/if}
	</section>

	<section class="card">
		{#if shown.length === 0}
			<p class="muted empty">Noch keine Profile. Lege oben das erste an.</p>
		{:else}
			<div class="table-wrap">
				<table>
					<thead>
						<tr><th>Name</th><th>Stand</th><th>Inhalte</th><th>Zuletzt geändert</th></tr>
					</thead>
					<tbody>
						{#each shown as profile (profile.id)}
							{const status = $derived(profileStatus(profile))}
							<tr>
								<td>
									<a href={`/profile/${profile.id}`}>{profile.name}</a>
									{#if profile.archived}<span class="tag">archiviert</span>{/if}
								</td>
								<td><span class={['tag', status.tone]}>{status.text}</span></td>
								<td>{profile.payload_count}</td>
								<td>{formatTime(profile.updated_at)}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
		{#if archivedCount > 0}
			<label class="check archived">
				<input type="checkbox" bind:checked={showArchived} />
				<span>Archivierte anzeigen ({archivedCount})</span>
			</label>
		{/if}
	</section>

<style>
	.import {
		align-items: center;
	}
	.import .help {
		flex: 1;
		min-width: 14rem;
	}
	.imported {
		margin-top: 1rem;
	}
	.imported ul {
		margin: 0.5rem 0;
	}
	.grow {
		flex: 1;
		min-width: 14rem;
	}
	.visually-hidden {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
	}
	form .error {
		flex-basis: 100%;
		margin: 0;
	}
	.empty {
		margin: 0;
	}
	.archived {
		margin: 0.75rem 0 0;
	}
	td:first-child {
		min-width: 12rem;
	}
</style>
