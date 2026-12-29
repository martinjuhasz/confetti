<script lang="ts">
	import { untrack } from 'svelte';
	import { goto, invalidateAll } from '$app/navigation';
	import { formatTime, profileStatus, send, api, type Diff, type PayloadBody, type Profile } from '#lib';
	import PayloadForm from '#lib/PayloadForm.svelte';
	import LinksCard from '#lib/LinksCard.svelte';
	import VariantsCard from '#lib/VariantsCard.svelte';
	import { t } from '#lib/i18n.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const profile = $derived(data.profile);
	const base = $derived(`/profiles/${profile?.id}`);
	const kindOf = (id: string) => data.kinds.find((k) => k.id === id);
	/** Kinds by group, in the order of their first appearance. */
	const categories = $derived([...Map.groupBy(data.kinds, (k) => k.category)]);

	let notice = $state('');
	let failure = $state('');

	/** Performs a change, reloads the state and shows success or failure. */
	async function act(work: () => Promise<unknown>, done = '') {
		failure = '';
		notice = '';
		try {
			await work();
			await invalidateAll();
			notice = done;
		} catch (e) {
			failure = e instanceof Error ? e.message : t('That did not work.');
		}
	}

	// General details
	const meta = () => ({
		name: profile?.name ?? '',
		description: profile?.description ?? '',
		organization: profile?.organization ?? '',
		removal_date: profile?.removal_date ?? '',
		consent_text: profile?.consent_text ?? ''
	});
	let form = $state(meta());
	// When switching to another profile (for example after duplicating), refill the inputs.
	// Watch only the ID: every change yields a new object, and that must not reset anything.
	const profileId = $derived(profile?.id);
	$effect(() => {
		void profileId;
		untrack(() => {
			form = meta();
			editing = null;
			adding = '';
			preview = null;
			diff = null;
			chosen = '';
		});
	});
	const tomorrow = new Date(Date.now() + 86_400_000).toISOString().slice(0, 10);
	const metaChanged = $derived(JSON.stringify(form) !== JSON.stringify(meta()));
	const saveMeta = (event: SubmitEvent) => {
		event.preventDefault();
		return act(async () => {
			await send('PUT', base, form);
			await invalidateAll();
			form = meta();
		}, t('Saved.'));
	};

	// Payloads
	let editing = $state<number | null>(null);
	let adding = $state('');
	let newKind = $state('mail');

	async function savePayload(body: PayloadBody, id?: number) {
		// The form shows per-field errors itself; so do not catch them here.
		await (id === undefined ? send('POST', `${base}/payloads`, body) : send('PUT', `${base}/payloads/${id}`, body));
		await invalidateAll();
		editing = null;
		adding = '';
		failure = '';
		notice = t('Saved.');
	}
	const removePayload = (id: number, title: string) =>
		confirm(t('Remove “{title}” from the draft?', { title })) && act(() => send('DELETE', `${base}/payloads/${id}`));

	// Publishing and versions
	let note = $state('');
	const canPublish = $derived(!!profile && profile.payload_count > 0 && (profile.draft_dirty || profile.latest_version === null));
	const publish = () =>
		act(async () => {
			await send('POST', `${base}/publish`, { note });
			note = '';
		}, t('Published.'));

	let preview = $state<{ title: string; xml: string } | null>(null);
	const showPreview = (title: string, path: string) =>
		act(async () => {
			preview = { title, xml: (await api<{ xml: string }>(path)).xml };
		});

	// Comparison of two states; without `to` the draft against the latest version.
	let diff = $state<(Diff & { title: string }) | null>(null);
	const showDiff = (to?: number) =>
		act(async () => {
			const result = await api<Diff>(`${base}/diff${to === undefined ? '' : `?to=${to}`}`);
			const title =
				result.from === null
					? to === undefined
						? t('Draft: everything new')
						: t('Version {to}: everything new', { to })
					: to === undefined
						? t('Draft compared with version {from}', { from: result.from })
						: t('Version {to} compared with version {from}', { to, from: result.from });
			diff = { ...result, title };
			preview = null;
		});
	const changeWord = { added: t('new'), removed: t('removed'), changed: t('changed') } as const;

	// Download per variant if the profile has placeholders.
	let chosen = $state<number | ''>('');
	const hasVariants = $derived((profile?.variables.length ?? 0) > 0);
	const downloadQuery = $derived(hasVariants && chosen !== '' ? `?variant=${chosen}` : '');

	// The profile as a whole
	const duplicate = () =>
		act(async () => {
			const copy = await send<Profile>('POST', `${base}/duplicate`);
			await goto(`/profile/${copy.id}`);
		});
	const setArchived = (archived: boolean) => act(() => send('POST', `${base}/archive`, { archived }));
	const remove = () =>
		confirm(t('Delete this profile permanently?')) &&
		act(async () => {
			await send('DELETE', base);
			await goto('/');
		});
</script>

<p><a href="/">← {t('All profiles')}</a></p>

{#if !profile}
	<p class="card" role="alert">{data.problem}</p>
{:else}
	{const status = $derived(profileStatus(profile))}
	<div class="head">
		<h1>{profile.name}</h1>
		<span class={['tag', status.tone]}>{status.text}</span>
		{#if profile.archived}<span class="tag">{t('archived')}</span>{/if}
	</div>

	{#if failure}<p class="card error" role="alert">{failure}</p>{/if}
	{#if notice}<p class="muted" role="status">{notice}</p>{/if}

	<section class="card">
		<h2>{t('Publish')}</h2>
		<p class="muted">
			{#if profile.payload_count === 0}
				{t('Add at least one payload first.')}
			{:else if profile.latest_version === null}
				{t('The draft has never been published. Only a version can be downloaded to a device.')}
			{:else if profile.draft_dirty}
				{t('The draft differs from version {current}. Publishing creates version {next}; it replaces the old one on the device.', {
					current: profile.latest_version,
					next: profile.latest_version + 1
				})}
			{:else}
				{t('Version {version} matches the draft.', { version: profile.latest_version })}
			{/if}
		</p>
		<div class="row">
			<input class="note" type="text" bind:value={note} placeholder={t('Note on the version (optional)')} maxlength="500" disabled={!canPublish} />
			<button class="primary" onclick={publish} disabled={!canPublish}>{t('Publish')}</button>
			<button onclick={() => showPreview(t('Preview of the draft'), `${base}/preview`)} disabled={profile.payload_count === 0}>
				{t('Preview')}
			</button>
			{#if profile.latest_version !== null && profile.draft_dirty}
				<button onclick={() => showDiff()}>{t('What is different?')}</button>
			{/if}
		</div>
	</section>

	<section class="card">
		<h2>{t('Payloads')}</h2>
		{#if profile.payloads.length === 0 && !adding}
			<p class="muted">{t('No payloads yet.')}</p>
		{/if}
		<ul class="payloads">
			{#each profile.payloads as payload (payload.id)}
				{const kind = $derived(kindOf(payload.kind))}
				<li>
					<div class="row between">
						<span>
							<strong>{payload.title}</strong>
							{#if payload.secrets.length}<span class="tag">{t('Password stored')}</span>{/if}
						</span>
						{#if editing !== payload.id}
							<span class="row">
								<button onclick={() => ((editing = payload.id), (adding = ''))} disabled={!kind}>{t('Edit')}</button>
								<button class="danger" onclick={() => removePayload(payload.id, payload.title)}>{t('Remove')}</button>
							</span>
						{/if}
					</div>
					{#if editing === payload.id && kind}
						<div class="editor">
							<PayloadForm {kind} {payload} siblings={profile.payloads} variables={profile.variables} onsave={(body) => savePayload(body, payload.id)} oncancel={() => (editing = null)} />
						</div>
					{/if}
				</li>
			{/each}
		</ul>

		{#if adding}
			{const kind = $derived(kindOf(adding))}
			{#if kind}
				<div class="editor">
					<h3 class="plain">{t('Add {kind}', { kind: kind.label })}</h3>
					{#key adding}
						<PayloadForm {kind} siblings={profile.payloads} variables={profile.variables} onsave={(body) => savePayload(body)} oncancel={() => (adding = '')} />
					{/key}
				</div>
			{/if}
		{:else}
			<div class="row add">
				<label for="new-kind">{t('Add:')}</label>
				<select id="new-kind" bind:value={newKind}>
					{#each categories as [category, kinds] (category)}
						<optgroup label={category}>
							{#each kinds as kind (kind.id)}<option value={kind.id}>{kind.label}</option>{/each}
						</optgroup>
					{/each}
				</select>
				<button onclick={() => ((adding = newKind), (editing = null))}>{t('Continue')}</button>
			</div>
		{/if}
	</section>

	<VariantsCard {profile} onchange={invalidateAll} />

	<section class="card">
		<h2>{t('Versions')}</h2>
		{#if profile.versions.length === 0}
			<p class="muted">{t('No version published yet.')}</p>
		{:else}
			<p class="muted">
				{t('The downloaded file contains the passwords in plain text. Open it in Safari on the iPhone, then install it in Settings.')}
			</p>
			{#if hasVariants}
				<label class="row choose">
					<span>{t('Download as')}</span>
					<select bind:value={chosen}>
						<option value="">{t('Choose a variant')}</option>
						{#each profile.variants as variant (variant.id)}
							<option value={variant.id} disabled={!variant.complete}>{variant.complete ? variant.name : t('{name} (values missing)', { name: variant.name })}</option>
						{/each}
					</select>
				</label>
			{/if}
			<div class="table-wrap">
				<table>
					<thead>
						<tr><th>{t('Version')}</th><th>{t('Published')}</th><th>{t('By')}</th><th>{t('Note')}</th><th></th></tr>
					</thead>
					<tbody>
						{#each profile.versions as version (version.number)}
							<tr>
								<td>{version.number}</td>
								<td>{formatTime(version.published_at)}</td>
								<td>{version.published_by ?? '–'}</td>
								<td>{version.note || '–'}</td>
								<td class="row">
									{#if hasVariants && chosen === ''}
										<button disabled title={t('Choose a variant above first')}>{t('Download')}</button>
									{:else}
										<a class="btn" href={`/api${base}/versions/${version.number}/download${downloadQuery}`} download>{t('Download')}</a>
									{/if}
									<button onclick={() => showPreview(t('Preview of version {version}', { version: version.number }), `${base}/versions/${version.number}/preview`)}>
				{t('Preview')}
			</button>
									<button onclick={() => showDiff(version.number)}>{t('Changes')}</button>
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>

	{#if diff}
		<section class="card">
			<div class="row between">
				<h2>{diff.title}</h2>
				<button onclick={() => (diff = null)}>{t('Close')}</button>
			</div>
			{#if diff.changes.length === 0}
				<p class="muted">{t('No difference.')}</p>
			{/if}
			{#each diff.changes as change (change.title + change.change)}
				<h3 class="plain">{change.title} <span class={['tag', { ok: change.change === 'added', warn: change.change === 'removed' }]}>{changeWord[change.change]}</span></h3>
				{#if change.lines.length}
					<div class="table-wrap">
						<table class="diff">
							<thead><tr><th>{t('Field')}</th><th>{t('Before')}</th><th>{t('Now')}</th></tr></thead>
							<tbody>
								{#each change.lines as line (line.label)}
									<tr><td>{line.label}</td><td>{line.before ?? '–'}</td><td>{line.after ?? '–'}</td></tr>
								{/each}
							</tbody>
						</table>
					</div>
				{/if}
			{/each}
			<p class="help">{t('Passwords and other secret content never appear here, only the fact that they changed.')}</p>
		</section>
	{/if}

	{#if preview}
		<section class="card preview">
			<div class="row between">
				<h2>{preview.title}</h2>
				<button onclick={() => (preview = null)}>{t('Close')}</button>
			</div>
			<p class="muted">{t('Passwords are redacted, files only named.')}</p>
			<pre>{preview.xml}</pre>
		</section>
	{/if}

	<LinksCard profileId={profile.id} published={profile.latest_version !== null} {hasVariants} variants={profile.variants} />

	<section class="card">
		<h2>{t('General')}</h2>
		<form onsubmit={saveMeta} class="meta">
			<label class="field">
				<span class="label">{t('Name')}&nbsp;*</span>
				<input type="text" bind:value={form.name} maxlength="100" required />
				<span class="help">{t('This is the name of the profile in the device’s settings.')}</span>
			</label>
			<label class="field">
				<span class="label">{t('Description')}</span>
				<textarea rows="2" bind:value={form.description} maxlength="1000"></textarea>
				<span class="help">{t('Visible on the device; the portal appends version and date itself.')}</span>
			</label>
			<label class="field">
				<span class="label">{t('Organization')}</span>
				<input type="text" bind:value={form.organization} maxlength="100" />
			</label>
			<label class="field">
				<span class="label">{t('Notice before installation')}</span>
				<textarea rows="2" bind:value={form.consent_text} maxlength="2000"></textarea>
				<span class="help">{t('The device shows the text and asks for confirmation before it installs the profile.')}</span>
			</label>
			<label class="field">
				<span class="label">{t('Remove automatically on')}</span>
				<input type="date" bind:value={form.removal_date} min={tomorrow} />
				<span class="help">{t('On this day the device deletes the profile together with its accounts and settings. Leave empty to keep it.')}</span>
			</label>
			<label class="field">
				<span class="label">{t('Identifier')}</span>
				<input type="text" value={profile.identifier} readonly />
				<span class="help">{t('Stays the same forever, so that a new version replaces the old one on the device.')}</span>
			</label>
			<button type="submit" class="primary" disabled={!metaChanged || !form.name.trim()}>{t('Save')}</button>
		</form>
	</section>

	<section class="card">
		<h2>{t('Profile')}</h2>
		<div class="row">
			<button onclick={duplicate}>{t('Duplicate')}</button>
			{#if profile.archived}
				<button onclick={() => setArchived(false)}>{t('Restore')}</button>
			{:else}
				<button onclick={() => setArchived(true)}>{t('Archive')}</button>
			{/if}
			{#if profile.versions.length === 0}
				<button class="danger" onclick={remove}>{t('Delete')}</button>
			{/if}
		</div>
		<p class="help"><a href={`/audit?profile=${profile.id}`}>{t('View the audit log of this profile')}</a></p>
		<p class="help">
			{t('Duplicating copies the draft including passwords into an independent profile.')}
			{#if profile.versions.length > 0}{t('A published profile can be archived but not deleted.')}{/if}
		</p>
	</section>
{/if}

<style>
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.6rem;
		margin-bottom: 1rem;
	}
	.head h1 {
		margin: 0;
	}
	.note {
		flex: 1;
		min-width: 12rem;
	}
	.choose {
		align-items: center;
		margin-bottom: 0.75rem;
	}
	.choose select {
		width: auto;
	}
	.diff td {
		vertical-align: top;
		overflow-wrap: anywhere;
	}
	.between {
		justify-content: space-between;
	}
	.payloads {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.payloads li {
		padding: 0.6rem 0;
		border-bottom: 1px solid var(--border);
	}
	.editor {
		margin-top: 0.75rem;
		padding: 1rem;
		border: 1px solid var(--border);
		border-radius: 8px;
		background: var(--bg);
	}
	.editor :global(input),
	.editor :global(select) {
		background: var(--surface);
	}
	h3.plain {
		margin-top: 0;
		padding-top: 0;
		border-top: none;
	}
	.add {
		margin-top: 0.9rem;
	}
	.add select {
		width: auto;
	}
	.meta {
		max-width: 34rem;
	}
	pre {
		margin: 0;
		padding: 0.75rem;
		overflow-x: auto;
		background: var(--bg);
		border: 1px solid var(--border);
		border-radius: 8px;
		font-size: 0.8rem;
		tab-size: 2;
	}
	td.row {
		flex-wrap: nowrap;
	}
</style>
