<script lang="ts">
	import { goto } from '$app/navigation';
	import { formatTime, profileStatus, send, type Profile } from '#lib';
	import InstallSteps from '#lib/InstallSteps.svelte';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const isAdmin = $derived(data.user?.role === 'admin');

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
</script>

<h1>Profile</h1>

{#if !isAdmin}
	{#if data.shared.length === 0}
		<p class="card">
			Für dich ist noch kein Profil freigegeben. Sobald ein Admin eines freigibt, kannst du es hier auf dein
			Gerät laden.
		</p>
	{:else}
		<p class="muted">Diese Profile sind für dich freigegeben. Die Datei enthält die Passwörter der Konten.</p>
		{#each data.shared as profile (profile.id)}
			<section class="card shared">
				<div>
					<h2>{profile.name}</h2>
					{#if profile.description}<p>{profile.description}</p>{/if}
					<p class="muted">Version {profile.version} vom {formatTime(profile.published_at)}</p>
				</div>
				<a class="btn load" href={`/api/shared/${profile.id}/download`} download>Laden</a>
			</section>
		{/each}
		<section class="card">
			<h2>So kommt das Profil aufs Gerät</h2>
			<InstallSteps />
		</section>
	{/if}
{:else}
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
{/if}

<style>
	.shared {
		display: flex;
		flex-wrap: wrap;
		gap: 1rem;
		align-items: center;
		justify-content: space-between;
	}
	.shared h2,
	.shared p {
		margin: 0 0 0.25rem;
	}
	.load {
		background: var(--accent);
		border-color: var(--accent);
		color: var(--accent-text);
		font-weight: 600;
		padding: 0.6rem 1.6rem;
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
