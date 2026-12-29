<script lang="ts">
	import { invalidateAll } from '$app/navigation';
	import { formatTime, roleLabel, send, type User } from '#lib';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	let failure = $state('');
	async function setAll(user: User, all: boolean) {
		failure = '';
		try {
			await send('PUT', `/users/${user.id}`, { all_profiles: all });
		} catch (e) {
			failure = e instanceof Error ? e.message : 'Speichern fehlgeschlagen.';
		}
		await invalidateAll();
	}
</script>

<h1>Nutzer</h1>

{#if data.denied}
	<p class="card" role="alert">Diese Seite ist Admins vorbehalten.</p>
{:else}
	<p class="muted">
		Wer sich anmeldet, erscheint hier. Die Rolle kommt bei jeder Anmeldung aus den Gruppen des
		Anmeldedienstes. Leser sehen nur Profile, die einzeln für sie freigegeben sind, außer du erlaubst hier alle.
	</p>
	{#if failure}<p class="error" role="alert">{failure}</p>{/if}
	<div class="card">
		<table>
			<thead>
				<tr><th>Name</th><th>E-Mail</th><th>Rolle</th><th>Sieht</th><th>Letzte Anmeldung</th></tr>
			</thead>
			<tbody>
				{#each data.users as user (user.id)}
					<tr>
						<td>{user.name}</td>
						<td>{user.email ?? '–'}</td>
						<td>{roleLabel[user.role]}</td>
						<td>
							{#if user.role === 'admin'}
								alles
							{:else}
								<label class="all">
									<input type="checkbox" checked={user.all_profiles} onchange={(e) => setAll(user, e.currentTarget.checked)} />
									alle Profile
								</label>
							{/if}
						</td>
						<td>{formatTime(user.last_login_at)}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
{/if}

<style>
	.all {
		display: flex;
		gap: 0.4rem;
		align-items: center;
	}
	.card {
		overflow-x: auto;
	}
	table {
		width: 100%;
		border-collapse: collapse;
	}
	th,
	td {
		text-align: left;
		padding: 0.5rem 0.75rem;
		border-bottom: 1px solid var(--border);
		white-space: nowrap;
	}
	th {
		font-size: 0.8rem;
		color: var(--muted);
		font-weight: 600;
	}
	tbody tr:last-child td {
		border-bottom: none;
	}
</style>
