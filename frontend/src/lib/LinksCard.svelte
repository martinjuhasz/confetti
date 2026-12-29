<script lang="ts">
	import { api, ApiError, formatTime, send, type CreatedLink, type DownloadLink, type LinkStatus, type Variant } from '#lib';

	interface Props {
		profileId: number;
		/** Ohne veröffentlichte Version gibt es nichts auszuliefern. */
		published: boolean;
		/** Hat das Profil Platzhalter, gehört jeder Link zu einer Variante. */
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
		[1, '1 Stunde'],
		[24, '1 Tag'],
		[168, '7 Tage'],
		[720, '30 Tage']
	] as const;
	const statusText: Record<LinkStatus, string> = {
		active: 'aktiv',
		expired: 'abgelaufen',
		revoked: 'widerrufen',
		used: 'verbraucht'
	};

	async function load() {
		try {
			links = await api<DownloadLink[]>(base);
		} catch (e) {
			failure = e instanceof Error ? e.message : 'Links konnten nicht geladen werden.';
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
			else failure = e instanceof Error ? e.message : 'Anlegen fehlgeschlagen.';
		} finally {
			busy = false;
		}
	}

	async function revoke(link: DownloadLink) {
		if (!confirm(`Link „${link.label}“ widerrufen? Er funktioniert danach nicht mehr.`)) return;
		failure = '';
		try {
			await send('DELETE', `${base}/${link.id}`);
			if (created?.link.id === link.id) created = null;
			await load();
		} catch (e) {
			failure = e instanceof Error ? e.message : 'Widerrufen fehlgeschlagen.';
		}
	}

	async function copy() {
		if (!created) return;
		await navigator.clipboard.writeText(created.url);
		copied = true;
	}
</script>

<section class="card">
	<h2>Auslieferung per Link</h2>
	<p class="muted">
		Ein Link führt auf eine Anleitungsseite und liefert immer die neueste veröffentlichte Version. Wer ihn hat,
		bekommt die Passwörter im Klartext, ganz ohne Anmeldung. Deshalb kurze Laufzeiten wählen.
	</p>

	{#if !published}
		<p class="muted">Veröffentliche zuerst eine Version.</p>
	{:else if hasVariants && variants.length === 0}
		<p class="muted">Das Profil hat Platzhalter. Lege oben unter „Varianten“ zuerst eine Variante an.</p>
	{:else}
		<form class="row create" onsubmit={create}>
			{#if hasVariants}
				<label>
					<span class="label">Variante</span>
					<select bind:value={variantId} aria-invalid={errors.variant_id ? 'true' : undefined}>
						<option value="">Bitte wählen</option>
						{#each variants as variant (variant.id)}
							<option value={variant.id} disabled={!variant.complete}>{variant.name}{variant.complete ? '' : ' (Werte fehlen)'}</option>
						{/each}
					</select>
				</label>
			{/if}
			<label class="grow">
				<span class="label">Für wen oder welches Gerät</span>
				<input type="text" bind:value={label} maxlength="100" placeholder="zum Beispiel: Erikas iPhone" aria-invalid={errors.label ? 'true' : undefined} />
			</label>
			<label>
				<span class="label">Gültig für</span>
				<select bind:value={hours}>
					{#each lifetimes as [value, text] (value)}<option {value}>{text}</option>{/each}
				</select>
			</label>
			<label class="check once">
				<input type="checkbox" bind:checked={singleUse} />
				<span>nur ein Abruf</span>
			</label>
			<button type="submit" class="primary" disabled={busy || !label.trim() || (hasVariants && variantId === '')}>Link anlegen</button>
		</form>
		{#if errors.label}<p class="field-error" role="alert">{errors.label}</p>{/if}
		{#if errors.variant_id}<p class="field-error" role="alert">{errors.variant_id}</p>{/if}
	{/if}
	{#if failure}<p class="error" role="alert">{failure}</p>{/if}

	{#if created}
		<div class="created">
			<img src={`data:image/svg+xml;base64,${btoa(created.qr_svg)}`} alt="QR-Code mit der Adresse des Links" width="180" height="180" />
			<div>
				<strong>Link „{created.link.label}“ ist angelegt.</strong>
				<p class="muted">
					Die Adresse wird nur jetzt angezeigt; gespeichert ist sie nicht. Mit der Kamera des iPhones scannen oder
					kopieren und schicken.
				</p>
				<input type="text" readonly value={created.url} onfocus={(e) => e.currentTarget.select()} aria-label="Adresse des Links" />
				<div class="row actions">
					<button type="button" onclick={copy}>{copied ? 'Kopiert' : 'Adresse kopieren'}</button>
					<button type="button" onclick={() => (created = null)}>Ausblenden</button>
				</div>
			</div>
		</div>
	{/if}

	{#if links.length > 0}
		<div class="table-wrap">
			<table>
				<thead>
					<tr><th>Für</th><th>Stand</th><th>Gültig bis</th><th>Abrufe</th><th>Zuletzt geladen</th><th></th></tr>
				</thead>
				<tbody>
					{#each links as link (link.id)}
						<tr>
							<td>{link.label}{#if link.variant} <span class="muted">({link.variant})</span>{/if}{#if link.single_use} <span class="tag">einmalig</span>{/if}</td>
							<td><span class={['tag', { ok: link.status === 'active' }]}>{statusText[link.status]}</span></td>
							<td>{formatTime(link.expires_at)}</td>
							<td>{link.use_count}</td>
							<td>
								{#if link.last_used_at}Version {link.last_version}, {formatTime(link.last_used_at)}{:else}–{/if}
							</td>
							<td>
								{#if link.status === 'active'}
									<button class="danger" onclick={() => revoke(link)}>Widerrufen</button>
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
		<p class="help">
			Das Portal sieht, wann welche Version geladen wurde. Ob sie am Gerät installiert oder wieder gelöscht wurde,
			erfährt es auf diesem Weg nicht.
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
