<script lang="ts">
	import { goto } from '$app/navigation';
	import { invalidateAll } from '$app/navigation';
	import { formatTime, profileStatus, readFile, send, type ImportResult, type Profile } from '#lib';
	import { t } from '#lib/i18n.js';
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
			error = e instanceof Error ? e.message : t('Creating failed.');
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
			if (file.size > 1_400_000) throw new Error(t('The file is larger than 1.4 MB.'));
			imported = await send<ImportResult>('POST', '/profiles/import', { file: await readFile(file) });
			await invalidateAll();
		} catch (e) {
			importError = e instanceof Error ? e.message : t('Import failed.');
		} finally {
			importing = false;
			input.value = '';
		}
	}
</script>

<h1>{t('Profiles')}</h1>

	<p class="muted">
		{t('A profile bundles accounts and settings for a device. You edit the draft; only a published version can be downloaded.')}
	</p>

	<form class="card row" onsubmit={create}>
		<label class="grow">
			<span class="visually-hidden">{t('Name of the new profile')}</span>
			<input type="text" bind:value={name} placeholder={t('Name of the new profile')} maxlength="100" required />
		</label>
		<button type="submit" class="primary" disabled={creating || !name.trim()}>{t('Create profile')}</button>
		{#if error}<p class="error" role="alert">{error}</p>{/if}
	</form>

	<section class="card">
		<div class="row import">
			<label class="btn">
				{importing ? t('Importing …') : t('Import an existing profile')}
				<input class="visually-hidden" type="file" accept=".mobileconfig,application/x-apple-aspen-config" onchange={importFile} disabled={importing} />
			</label>
			<span class="help">{t('A .mobileconfig file, for example from Apple Configurator. It is imported as a draft.')}</span>
		</div>
		{#if importError}<p class="error" role="alert">{importError}</p>{/if}
		{#if imported}
			{const raw = $derived(imported.imported.filter((i) => i.mode === 'raw').length)}
			<div class="imported" role="status">
				<strong>{t('“{name}” has been imported.', { name: imported.profile.name })}</strong>
				<ul>
					{#each imported.imported as item, i (i)}
						<li>{item.title}{#if item.mode === 'raw'} <span class="tag">{t('unchanged as XML')}</span>{/if}</li>
					{/each}
				</ul>
				{#if raw > 0}
					<p class="muted">
						{raw === 1
							? t('One payload fits no form and is therefore kept unchanged as XML. Nothing is lost.')
							: t('{count} payloads fit no form and are therefore kept unchanged as XML. Nothing is lost.', { count: raw })}
					</p>
				{/if}
				<p class="muted">
					{#if imported.kept_identity}
						{t('The identifier and UUID come from the file: a version from conf:etti replaces the existing profile on the device.')}
					{:else}
						{t('The identifier of the file is already taken here. The profile got its own and sits next to the existing one on the device.')}
					{/if}
				</p>
				<a class="btn" href={`/profile/${imported.profile.id}`}>{t('Go to profile')}</a>
			</div>
		{/if}
	</section>

	<section class="card">
		{#if shown.length === 0}
			<p class="muted empty">{t('No profiles yet. Create the first one above.')}</p>
		{:else}
			<div class="table-wrap">
				<table>
					<thead>
						<tr><th>{t('Name')}</th><th>{t('Status')}</th><th>{t('Payloads')}</th><th>{t('Last changed')}</th></tr>
					</thead>
					<tbody>
						{#each shown as profile (profile.id)}
							{const status = $derived(profileStatus(profile))}
							<tr>
								<td>
									<a href={`/profile/${profile.id}`}>{profile.name}</a>
									{#if profile.archived}<span class="tag">{t('archived')}</span>{/if}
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
				<span>{t('Show archived ({count})', { count: archivedCount })}</span>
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
