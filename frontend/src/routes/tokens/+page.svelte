<script lang="ts">
	import { ApiError, formatTime, send, type ApiToken } from '#lib';
	import { t } from '#lib/i18n.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	let tokens = $state<ApiToken[]>([]);
	$effect(() => {
		tokens = data.tokens;
	});

	let name = $state('');
	let busy = $state(false);
	let error = $state('');
	// The token is known only right after creating it.
	let fresh = $state<{ name: string; token: string } | null>(null);
	let copied = $state(false);

	async function create(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		error = '';
		try {
			const created = await send<{ token: string; tokens: ApiToken[] }>('POST', '/tokens', { name });
			fresh = { name: name.trim(), token: created.token };
			copied = false;
			tokens = created.tokens;
			name = '';
		} catch (e) {
			error = e instanceof ApiError ? (e.fields[0]?.message ?? e.message) : t('Creating failed.');
		} finally {
			busy = false;
		}
	}

	async function revoke(token: ApiToken) {
		if (!confirm(t('Revoke the token “{name}”? Whatever uses it loses access immediately.', { name: token.name }))) return;
		error = '';
		try {
			tokens = await send<ApiToken[]>('DELETE', `/tokens/${token.id}`);
			if (fresh?.name === token.name) fresh = null;
		} catch (e) {
			error = e instanceof ApiError ? e.message : t('Revoking failed.');
		}
	}

	async function copy() {
		if (!fresh) return;
		await navigator.clipboard.writeText(fresh.token);
		copied = true;
	}
</script>

<h1>{t('API tokens')}</h1>

{#if data.denied}
	<p class="card" role="alert">{t('Please sign in.')}</p>
{:else}
	<p class="muted">
		{t('A token lets a script or an agent use the API without signing in in a browser. It may do everything you may, except manage tokens.')}
	</p>
	<p class="muted">
		{t('Whoever has a token can create links and thereby read every password. Hand it out as carefully as a password.')}
	</p>

	<form class="card row" onsubmit={create}>
		<input
			type="text"
			bind:value={name}
			maxlength="60"
			placeholder={t('What the token is for, for example: homelab agent')}
			aria-label={t('Name of the new token')}
			required
		/>
		<button class="primary" disabled={busy || name.trim() === ''}>{t('Create token')}</button>
	</form>
	{#if error}<p class="error" role="alert">{error}</p>{/if}

	{#if fresh}
		<div class="card fresh" role="status">
			<p><strong>{t('Token “{name}” created.', { name: fresh.name })}</strong> {t('Copy it now; it cannot be shown again.')}</p>
			<div class="row">
				<input type="text" readonly value={fresh.token} aria-label={t('The new token')} onfocus={(e) => e.currentTarget.select()} />
				<button type="button" onclick={copy}>{copied ? t('Copied') : t('Copy')}</button>
			</div>
			<p class="help">{t('Send it with every request as the header:')} <code>Authorization: Bearer …</code></p>
		</div>
	{/if}

	<div class="card table-wrap">
		{#if tokens.length === 0}
			<p class="muted">{t('No tokens yet.')}</p>
		{:else}
			<table>
				<thead>
					<tr><th>{t('Name')}</th><th>{t('Created')}</th><th>{t('Last used')}</th><th></th></tr>
				</thead>
				<tbody>
					{#each tokens as token (token.id)}
						<tr>
							<td>{token.name}</td>
							<td>{formatTime(token.created_at)}, {token.created_by}</td>
							<td>{token.last_used_at ? formatTime(token.last_used_at) : t('never')}</td>
							<td class="actions"><button class="danger" onclick={() => revoke(token)}>{t('Revoke')}</button></td>
						</tr>
					{/each}
				</tbody>
			</table>
		{/if}
	</div>
{/if}

<style>
	.row {
		display: flex;
		gap: 0.5rem;
	}
	.row input {
		flex: 1;
		min-width: 0;
	}
	.fresh input {
		font-family: ui-monospace, monospace;
	}
	.actions {
		text-align: right;
	}
</style>
