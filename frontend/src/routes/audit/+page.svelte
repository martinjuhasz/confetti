<script lang="ts">
	import { formatTime } from '#lib';
	import { t } from '#lib/i18n.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<h1>{t('Audit log')}</h1>

{#if data.denied}
	<p class="card" role="alert">{t('Please sign in.')}</p>
{:else}
	<p class="muted">
		{t('Who changed, published or downloaded what and when; the latest 300 entries. Passwords and the URLs of links never appear here.')}
		{#if data.filtered}<a href="/audit">{t('Show all profiles')}</a>{/if}
	</p>
	<div class="card table-wrap">
		{#if data.entries.length === 0}
			<p class="muted">{t('No entries yet.')}</p>
		{:else}
			<table>
				<thead>
					<tr><th>{t('Time')}</th><th>{t('Who')}</th><th>{t('Profile')}</th><th>{t('What')}</th></tr>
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
