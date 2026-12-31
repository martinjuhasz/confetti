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
	// The instance serves the guide and the description of its API itself.
	const guide = `${location.origin}/api/docs`;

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

<div class="page">
	<div class="intro">
		<h1>{t('API tokens')}</h1>
		{#if !data.denied}
			<p>{t('A token lets a script or an agent use the API without signing in in a browser. It may do everything you may, except manage tokens.')}</p>
		{/if}
	</div>

	{#if data.denied}
		<p class="alert" role="alert">{t('Please sign in.')}</p>
	{:else}
		<p class="note" role="note">
			{t('Whoever has a token can create links and thereby read every password. Hand it out as carefully as a password.')}
		</p>

		<section class="card">
			<h2>{t('New token')}</h2>
			<form class="create" onsubmit={create}>
				<label class="field">
					<span class="label">{t('What the token is for')}</span>
					<input type="text" bind:value={name} maxlength="60" placeholder={t('for example: homelab agent')} required />
				</label>
				<button class="primary" disabled={busy || name.trim() === ''}>{t('Create token')}</button>
			</form>
			{#if error}<p class="field-error" role="alert">{error}</p>{/if}
			<p class="help">{t('Guide for scripts and agents:')} <a href={guide}>{guide}</a></p>
		</section>

		{#if fresh}
			<section class="fresh" role="status">
				<h2>{t('Token “{name}” created', { name: fresh.name })}</h2>
				<p>{t('Copy it now. It cannot be shown again.')}</p>
				<div class="create">
					<input type="text" readonly value={fresh.token} aria-label={t('The new token')} onfocus={(e) => e.currentTarget.select()} />
					<button type="button" class="copy" onclick={copy}>{copied ? t('Copied') : t('Copy')}</button>
				</div>
				<p class="how">{t('Send it with every request as the header:')} <code>Authorization: Bearer …</code></p>
				<p class="how">{t('Give your script or agent the token and this address. Everything else is described there:')} <a href={guide}>{guide}</a></p>
			</section>
		{/if}

		<section class="card">
			<h2>{t('Existing tokens')}</h2>
			{#if tokens.length === 0}
				<p class="muted">{t('No tokens yet.')}</p>
			{:else}
				<div class="table-wrap">
					<table>
						<thead>
							<tr>
								<th scope="col">{t('Name')}</th>
								<th scope="col">{t('Created')}</th>
								<th scope="col">{t('Last used')}</th>
								<th scope="col"><span class="visually-hidden">{t('Action')}</span></th>
							</tr>
						</thead>
						<tbody>
							{#each tokens as token (token.id)}
								<tr>
									<th scope="row">{token.name}</th>
									<td>{formatTime(token.created_at)}, {token.created_by}</td>
									<td>{token.last_used_at ? formatTime(token.last_used_at) : t('never')}</td>
									<td class="actions"><button class="small danger" onclick={() => revoke(token)}>{t('Revoke')}</button></td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
				<p class="help">{t('Revoking takes effect at once: whatever uses the token loses access.')}</p>
			{/if}
		</section>
	{/if}

	{#if data.version}<p class="help">conf:etti {data.version}</p>{/if}
</div>

<style>
	.page {
		width: 100%;
		max-width: 880px;
		display: flex;
		flex-direction: column;
		gap: 28px;
	}
	.intro {
		display: flex;
		flex-direction: column;
		gap: 10px;
		max-width: 680px;
	}
	.intro p {
		font-size: 16px;
		color: var(--muted);
	}
	.create {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: 10px;
	}
	.create .field,
	.create > input {
		flex: 1 1 320px;
		width: auto;
	}
	table {
		min-width: 560px;
	}
	/* The one moment the token is visible: dark, so that it cannot be overlooked. */
	.fresh {
		display: flex;
		flex-direction: column;
		gap: 14px;
		padding: 24px;
		border-radius: 20px;
		background: var(--panel);
		color: var(--on-panel);
	}
	.fresh input {
		border-color: var(--panel-field-line);
		background: var(--panel-field);
		font-family: var(--mono);
		font-size: 14px;
	}
	.fresh .copy {
		background: var(--g-network);
		border-color: var(--g-network);
		color: var(--on-pastel);
	}
	.fresh :global(:focus-visible) {
		outline-color: var(--on-panel);
	}
	.how {
		font-size: 14px;
		color: var(--on-panel-muted);
	}
	.how code,
	.how a {
		color: var(--on-panel);
	}
	.how a,
	.help a {
		overflow-wrap: anywhere;
	}
</style>
