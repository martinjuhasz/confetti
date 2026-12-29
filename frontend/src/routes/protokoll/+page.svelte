<script lang="ts">
	import { formatTime } from '#lib';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<h1>Protokoll</h1>

{#if data.denied}
	<p class="card" role="alert">Diese Seite ist Admins vorbehalten.</p>
{:else}
	<p class="muted">
		Wer wann was geändert, veröffentlicht, freigegeben oder geladen hat; die neuesten 300 Einträge. Passwörter
		und die Adressen von Links stehen hier nie.
		{#if data.filtered}<a href="/protokoll">Alle Profile anzeigen</a>{/if}
	</p>
	<div class="card table-wrap">
		{#if data.entries.length === 0}
			<p class="muted">Noch keine Einträge.</p>
		{:else}
			<table>
				<thead>
					<tr><th>Zeit</th><th>Wer</th><th>Profil</th><th>Was</th></tr>
				</thead>
				<tbody>
					{#each data.entries as entry (entry.id)}
						<tr>
							<td class="nowrap">{formatTime(entry.at)}</td>
							<td class="nowrap">{entry.actor}</td>
							<td>
								{#if entry.profile_id}
									<a href={`/profile/${entry.profile_id}`}>{entry.profile_name}</a>
								{:else}
									{entry.profile_name ?? '–'}
								{/if}
							</td>
							<td>{entry.text}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		{/if}
	</div>
{/if}

<style>
	.nowrap {
		white-space: nowrap;
	}
</style>
