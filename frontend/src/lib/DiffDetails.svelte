<script lang="ts">
	import type { Diff } from '#lib';
	import { t } from '#lib/i18n.js';

	/** What changed between two states, field by field. */
	let { diff }: { diff: Diff } = $props();
	const word = { added: t('new'), removed: t('removed'), changed: t('changed') } as const;
</script>

{#if diff.changes.length === 0}
	<p class="lede">{t('No difference.')}</p>
{/if}
{#each diff.changes as change (change.title + change.change)}
	<div class="change">
		<p class="title">
			{change.title}
			<span class={['pill', { ok: change.change === 'added', warn: change.change !== 'added' }]}>{word[change.change]}</span>
		</p>
		{#if change.lines.length}
			<div class="table-wrap">
				<table>
					<thead><tr><th scope="col">{t('Field')}</th><th scope="col">{t('Before')}</th><th scope="col">{t('Now')}</th></tr></thead>
					<tbody>
						{#each change.lines as line (line.label)}
							<tr><th scope="row">{line.label}</th><td>{line.before ?? '–'}</td><td>{line.after ?? '–'}</td></tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</div>
{/each}
<p class="help">{t('Passwords and other secret content never appear here, only the fact that they changed.')}</p>

<style>
	.change {
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.title {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		font-weight: 600;
	}
	th,
	td {
		width: 33%;
		vertical-align: top;
		overflow-wrap: anywhere;
	}
</style>
