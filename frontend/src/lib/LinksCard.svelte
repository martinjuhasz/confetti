<script lang="ts">
	import { api, ApiError, formatTime, send, type CreatedLink, type DownloadLink, type LinkStatus, type Variant } from '#lib';
	import { t } from '#lib/i18n.js';

	interface Props {
		profileId: number;
		/** Without a published version there is nothing to deliver. */
		published: boolean;
		/** If the profile has placeholders, every link belongs to a variant. */
		hasVariants: boolean;
		variants: Variant[];
	}
	let { profileId, published, hasVariants, variants }: Props = $props();
	let variantId = $state<number | ''>('');
	const base = $derived(`/profiles/${profileId}/links`);

	let links = $state<DownloadLink[]>([]);
	let created = $state<CreatedLink | null>(null);
	let failure = $state('');
	let errors = $state<Record<string, string>>({});
	let busy = $state(false);
	let copied = $state(false);

	let label = $state('');
	let hours = $state(24);
	let singleUse = $state(false);

	const lifetimes = [
		[1, t('1 hour')],
		[24, t('1 day')],
		[168, t('7 days')],
		[720, t('30 days')]
	] as const;
	const statusText: Record<LinkStatus, string> = {
		active: t('active'),
		expired: t('expired'),
		revoked: t('revoked'),
		used: t('used')
	};

	async function load() {
		try {
			links = await api<DownloadLink[]>(base);
		} catch (e) {
			failure = e instanceof Error ? e.message : t('Links could not be loaded.');
		}
	}
	$effect(() => {
		void base;
		created = null;
		load();
	});

	async function create(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		failure = '';
		errors = {};
		copied = false;
		try {
			created = await send<CreatedLink>('POST', base, {
				label,
				hours,
				single_use: singleUse,
				variant_id: hasVariants && variantId !== '' ? variantId : null
			});
			label = '';
			await load();
		} catch (e) {
			if (e instanceof ApiError && e.fields.length) errors = Object.fromEntries(e.fields.map((f) => [f.field, f.message]));
			else failure = e instanceof Error ? e.message : t('Creating failed.');
		} finally {
			busy = false;
		}
	}

	async function revoke(link: DownloadLink) {
		if (!confirm(t('Revoke link “{label}”? It will stop working afterwards.', { label: link.label }))) return;
		failure = '';
		try {
			await send('DELETE', `${base}/${link.id}`);
			if (created?.link.id === link.id) created = null;
			await load();
		} catch (e) {
			failure = e instanceof Error ? e.message : t('Revoking failed.');
		}
	}

	async function copy() {
		if (!created) return;
		await navigator.clipboard.writeText(created.url);
		copied = true;
	}
</script>

<section class="card">
	<h2>{t('Delivery by link')}</h2>
	<p class="muted">
		{t('A link leads to an install page and always delivers the latest published version. Anyone who has it gets the passwords in plain text, without signing in. So choose short lifetimes.')}
	</p>

	{#if !published}
		<p class="muted">{t('Publish a version first.')}</p>
	{:else if hasVariants && variants.length === 0}
		<p class="muted">{t('The profile has placeholders. First create a variant above under “Variants”.')}</p>
	{:else}
		<form class="row create" onsubmit={create}>
			{#if hasVariants}
				<label>
					<span class="label">{t('Variant')}</span>
					<select bind:value={variantId} aria-invalid={errors.variant_id ? 'true' : undefined}>
						<option value="">{t('Please choose')}</option>
						{#each variants as variant (variant.id)}
							<option value={variant.id} disabled={!variant.complete}>{variant.complete ? variant.name : t('{name} (values missing)', { name: variant.name })}</option>
						{/each}
					</select>
				</label>
			{/if}
			<label class="grow">
				<span class="label">{t('For whom or which device')}</span>
				<input type="text" bind:value={label} maxlength="100" placeholder={t('for example: Alex’s iPhone')} aria-invalid={errors.label ? 'true' : undefined} />
			</label>
			<label>
				<span class="label">{t('Valid for')}</span>
				<select bind:value={hours}>
					{#each lifetimes as [value, text] (value)}<option {value}>{text}</option>{/each}
				</select>
			</label>
			<label class="check once">
				<input type="checkbox" bind:checked={singleUse} />
				<span>{t('single download only')}</span>
			</label>
			<button type="submit" class="primary" disabled={busy || !label.trim() || (hasVariants && variantId === '')}>{t('Create link')}</button>
		</form>
		{#if errors.label}<p class="field-error" role="alert">{errors.label}</p>{/if}
		{#if errors.variant_id}<p class="field-error" role="alert">{errors.variant_id}</p>{/if}
	{/if}
	{#if failure}<p class="error" role="alert">{failure}</p>{/if}

	{#if created}
		<div class="created">
			<img src={`data:image/svg+xml;base64,${btoa(created.qr_svg)}`} alt={t('QR code with the URL of the link')} width="180" height="180" />
			<div>
				<strong>{t('Link “{label}” has been created.', { label: created.link.label })}</strong>
				<p class="muted">
					{t('The URL is shown only now; it is not stored. Scan it with the iPhone camera, or copy and send it.')}
				</p>
				<input type="text" readonly value={created.url} onfocus={(e) => e.currentTarget.select()} aria-label={t('URL of the link')} />
				<div class="row actions">
					<button type="button" onclick={copy}>{copied ? t('Copied') : t('Copy URL')}</button>
					<button type="button" onclick={() => (created = null)}>{t('Hide')}</button>
				</div>
			</div>
		</div>
	{/if}

	{#if links.length > 0}
		<div class="table-wrap">
			<table>
				<thead>
					<tr><th>{t('For')}</th><th>{t('Status')}</th><th>{t('Valid until')}</th><th>{t('Downloads')}</th><th>{t('Last downloaded')}</th><th></th></tr>
				</thead>
				<tbody>
					{#each links as link (link.id)}
						<tr>
							<td>{link.label}{#if link.variant} <span class="muted">({link.variant})</span>{/if}{#if link.single_use} <span class="tag">{t('single use')}</span>{/if}</td>
							<td><span class={['tag', { ok: link.status === 'active' }]}>{statusText[link.status]}</span></td>
							<td>{formatTime(link.expires_at)}</td>
							<td>{link.use_count}</td>
							<td>
								{#if link.last_used_at}{t('Version {version}, {time}', { version: link.last_version ?? '–', time: formatTime(link.last_used_at) })}{:else}–{/if}
							</td>
							<td>
								{#if link.status === 'active'}
									<button class="danger" onclick={() => revoke(link)}>{t('Revoke')}</button>
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
		<p class="help">
			{t('The portal sees when which version was downloaded. Whether it was installed on the device or deleted again, it cannot tell this way.')}
		</p>
	{/if}
</section>

<style>
	.create {
		align-items: flex-end;
		margin-bottom: 0.5rem;
	}
	.create .label {
		display: block;
		font-size: 0.85rem;
		font-weight: 600;
		margin-bottom: 0.2rem;
	}
	.grow {
		flex: 1;
		min-width: 14rem;
	}
	.once {
		margin: 0 0 0.45rem;
	}
	.created {
		display: flex;
		flex-wrap: wrap;
		gap: 1rem;
		margin: 1rem 0;
		padding: 1rem;
		border: 1px solid var(--accent);
		border-radius: 8px;
	}
	.created > div {
		flex: 1;
		min-width: 14rem;
	}
	.created img {
		background: #fff;
		border-radius: 6px;
	}
	.created p {
		margin: 0.25rem 0 0.6rem;
	}
	.actions {
		margin-top: 0.6rem;
	}
	.table-wrap {
		margin-top: 0.75rem;
	}
	td {
		white-space: nowrap;
	}
</style>
