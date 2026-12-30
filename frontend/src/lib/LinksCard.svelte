<script lang="ts">
	import { api, ApiError, formatDate, formatTime, send, type CreatedLink, type DownloadLink, type LinkStatus, type Variant } from '#lib';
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

<section class="card" id="links">
	<header>
		<h2>{t('Links')}</h2>
		<p>
			{t('A link leads to an install page and always delivers the latest published version. Anyone who has it gets the passwords in plain text, without signing in. So choose short lifetimes.')}
		</p>
	</header>

	{#if failure}<p class="alert" role="alert">{failure}</p>{/if}

	{#if links.length > 0}
		<div class="table-wrap">
			<table>
				<thead>
					<tr>
						<th scope="col">{t('For')}</th>
						{#if hasVariants}<th scope="col">{t('Variant')}</th>{/if}
						<th scope="col">{t('Status')}</th>
						<th scope="col">{t('Valid until')}</th>
						<th scope="col">{t('Downloads')}</th>
						<th scope="col"><span class="visually-hidden">{t('Action')}</span></th>
					</tr>
				</thead>
				<tbody>
					{#each links as link (link.id)}
						<tr>
							<th scope="row">{link.label}{#if link.single_use} <span class="pill">{t('single use')}</span>{/if}</th>
							{#if hasVariants}<td>{link.variant ?? '–'}</td>{/if}
							<td><span class={['pill', { ok: link.status === 'active' }]}>{statusText[link.status]}</span></td>
							<td title={formatTime(link.expires_at)}>{formatDate(link.expires_at)}</td>
							<td>
								{#if link.last_used_at}
									<span title={formatTime(link.last_used_at)}>{t('{count}, last version {version}', { count: link.use_count, version: link.last_version ?? '–' })}</span>
								{:else}
									{t('none yet')}
								{/if}
							</td>
							<td class="actions">
								{#if link.status === 'active'}
									<button class="small danger" onclick={() => revoke(link)}>{t('Revoke')}</button>
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{/if}

	{#if !published}
		<p class="lede">{t('Publish a version first.')}</p>
	{:else if hasVariants && variants.length === 0}
		<p class="lede">{t('The profile has placeholders. First create a variant in step 2.')}</p>
	{:else}
		<form class="new" onsubmit={create}>
			<h3>{t('New link')}</h3>
			<div class="inputs">
				{#if hasVariants}
					<label class="field variant">
						<span class="label">{t('Variant')}</span>
						<select bind:value={variantId} aria-invalid={errors.variant_id ? 'true' : undefined}>
							<option value="">{t('Please choose')}</option>
							{#each variants as variant (variant.id)}
								<option value={variant.id} disabled={!variant.complete}>{variant.complete ? variant.name : t('{name} (values missing)', { name: variant.name })}</option>
							{/each}
						</select>
					</label>
				{/if}
				<label class="field whom">
					<span class="label">{t('For whom or which device')}</span>
					<input type="text" bind:value={label} maxlength="100" placeholder={t('for example: Alex’s iPhone')} aria-invalid={errors.label ? 'true' : undefined} />
				</label>
				<label class="field valid">
					<span class="label">{t('Valid for')}</span>
					<select bind:value={hours}>
						{#each lifetimes as [value, text] (value)}<option {value}>{text}</option>{/each}
					</select>
				</label>
				<button type="submit" class="primary" disabled={busy || !label.trim() || (hasVariants && variantId === '')}>{t('Create link')}</button>
			</div>
			<label class="check">
				<input type="checkbox" bind:checked={singleUse} />
				{t('single download only')}
			</label>
			{#if errors.label}<p class="field-error" role="alert">{errors.label}</p>{/if}
			{#if errors.variant_id}<p class="field-error" role="alert">{errors.variant_id}</p>{/if}
		</form>
	{/if}

	{#if created}
		<div class="created" role="status">
			<img src={`data:image/svg+xml;base64,${btoa(created.qr_svg)}`} alt={t('QR code with the URL of the link')} width="180" height="180" />
			<div>
				<h3>{t('Link “{label}” has been created.', { label: created.link.label })}</h3>
				<p>{t('The URL is shown only now; it is not stored. Scan it with the iPhone camera, or copy and send it.')}</p>
				<input type="text" readonly value={created.url} onfocus={(e) => e.currentTarget.select()} aria-label={t('URL of the link')} />
				<div class="row">
					<button type="button" class="copy" onclick={copy}>{copied ? t('Copied') : t('Copy URL')}</button>
					<button type="button" class="hide" onclick={() => (created = null)}>{t('Hide')}</button>
				</div>
			</div>
		</div>
	{/if}
</section>

<style>
	section {
		gap: 16px;
		scroll-margin-top: 16px;
	}
	table {
		min-width: 680px;
	}
	.new {
		display: flex;
		flex-direction: column;
		gap: 12px;
		padding: 18px;
		border-radius: 14px;
		background: var(--ground);
	}
	.inputs {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: 10px;
	}
	.variant {
		flex: 1 1 150px;
	}
	.whom {
		flex: 2 1 220px;
	}
	.valid {
		flex: 1 1 120px;
	}
	/* The one moment the address is visible: dark, so that it cannot be overlooked. */
	.created {
		display: flex;
		flex-wrap: wrap;
		gap: 20px;
		padding: 20px;
		border-radius: 16px;
		background: var(--panel);
		color: var(--on-panel);
	}
	.created > div {
		flex: 1 1 260px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.created h3 {
		font-size: 18px;
	}
	.created p {
		font-size: 14px;
		color: var(--on-panel-muted);
	}
	.created img {
		background: #fff;
		border-radius: 12px;
	}
	.created input {
		background: var(--panel-field);
		border-color: var(--panel-field-line);
		font-family: var(--mono);
		font-size: 13px;
	}
	.copy {
		background: var(--g-network);
		border-color: var(--g-network);
		color: var(--on-pastel);
	}
	.hide {
		background: transparent;
		border-color: var(--panel-line);
		color: var(--on-panel);
	}
	.hide:hover:not(:disabled) {
		border-color: var(--on-panel);
		color: var(--on-panel);
	}
	.created :global(:focus-visible) {
		outline-color: var(--on-panel);
	}
</style>
