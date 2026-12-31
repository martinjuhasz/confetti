<script lang="ts">
	import { invalidateAll } from '$app/navigation';
	import { api, formatTime, send, type Diff } from '#lib';
	import DiffDetails from '#lib/DiffDetails.svelte';
	import LinksCard from '#lib/LinksCard.svelte';
	import { groupOf } from '#lib/groups.js';
	import { t } from '#lib/i18n.js';
	import Icon from '#lib/ui/Icon.svelte';
	import Tile from '#lib/ui/Tile.svelte';
	import XmlDialog from '#lib/ui/XmlDialog.svelte';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const profile = $derived(data.profile!);
	const base = $derived(`/profiles/${profile.id}`);
	const root = $derived(`/profile/${profile.id}`);
	const kindOf = (id: string | undefined) => data.kinds.find((k) => k.id === id);
	const group = $derived(groupOf(kindOf(profile.payloads[0]?.kind)));

	const latest = $derived(profile.latest_version);
	const nextVersion = $derived((latest ?? 0) + 1);
	const canPublish = $derived(profile.payload_count > 0 && (profile.draft_dirty || latest === null));
	/** Installed over an older version, iOS may drop the passwords of these accounts. */
	const removeFirst = $derived(profile.payloads.some((p) => ['mail', 'caldav', 'carddav'].includes(p.kind)));
	const hasVariants = $derived(profile.variables.length > 0);

	let failure = $state('');
	let note = $state('');
	let publishing = $state(false);
	async function publish() {
		publishing = true;
		failure = '';
		try {
			await send('POST', `${base}/publish`, { note });
			note = '';
			await invalidateAll();
		} catch (e) {
			failure = e instanceof Error ? e.message : t('That did not work.');
		} finally {
			publishing = false;
		}
	}

	// What publishing would change: the draft against the latest version.
	let pending = $state<Diff | null>(null);
	let details = $state(false);
	$effect(() => {
		void profile.updated_at;
		pending = null;
		details = false;
		if (!canPublish) return;
		let stale = false;
		api<Diff>(`${base}/diff`).then(
			(diff) => !stale && (pending = diff),
			() => {}
		);
		return () => (stale = true);
	});
	/** Group of the payload a change is about, found by its title; a removed one is no longer there. */
	const iconOf = (title: string) => groupOf(kindOf(profile.payloads.find((p) => p.title === title)?.kind));
	const changeWord = { added: t('new'), removed: t('removed') } as const;

	// What an earlier version changed, opened inside the history.
	let past = $state<Diff | null>(null);
	async function showPast(number: number) {
		if (past?.to === number) return void (past = null);
		failure = '';
		try {
			past = await api<Diff>(`${base}/diff?to=${number}`);
		} catch (e) {
			failure = e instanceof Error ? e.message : t('That did not work.');
		}
	}
	const oldest = $derived(Math.min(...profile.versions.map((v) => v.number)));

	let preview = $state<{ title: string; xml: string } | null>(null);
	async function showPreview() {
		failure = '';
		try {
			preview = { title: t('Preview of the draft'), xml: (await api<{ xml: string }>(`${base}/preview`)).xml };
		} catch (e) {
			failure = e instanceof Error ? e.message : t('That did not work.');
		}
	}

	// Download of the current version, per variant if the profile has placeholders.
	let chosen = $state<number | ''>('');
	const download = $derived(
		latest === null || (hasVariants && chosen === '')
			? null
			: `/api${base}/versions/${latest}/download${hasVariants ? `?variant=${chosen}` : ''}`
	);

	/** The checklist of the rail: what stands in the way of a profile that works for everybody. */
	const checks = $derived.by(() => {
		const list: { ok: boolean; text: string }[] = [];
		const payloads = profile.payloads.length;
		list.push(
			payloads === 0
				? { ok: false, text: t('No payload yet. Without one there is nothing to publish.') }
				: { ok: true, text: payloads === 1 ? t('1 payload saved') : t('{count} payloads saved', { count: payloads }) }
		);
		if (!hasVariants) {
			list.push({ ok: true, text: t('No placeholders: one profile for everybody') });
			return list;
		}
		const unused = profile.variables.filter((v) => !profile.payloads.some((p) => p.placeholders.includes(v.key)));
		const variables = profile.variables.length;
		list.push(
			unused.length === 0
				? { ok: true, text: variables === 1 ? t('1 placeholder, in use') : t('{count} placeholders, all in use', { count: variables }) }
				: { ok: false, text: t('{placeholders} is not used in any payload.', { placeholders: unused.map((v) => `{{${v.key}}}`).join(', ') }) }
		);
		const incomplete = profile.variants.filter((v) => !v.complete);
		if (profile.variants.length === 0) {
			list.push({ ok: false, text: t('No variant yet. Without one there is neither a link nor a file.') });
		} else if (incomplete.length === 0) {
			list.push({ ok: true, text: t('All variants complete') });
		} else {
			list.push({
				ok: false,
				text: t('{complete} of {all} variants complete. Values are missing for {names}; until then there is no link for them.', {
					complete: profile.variants.length - incomplete.length,
					all: profile.variants.length,
					names: incomplete.map((v) => v.name).join(', ')
				})
			});
		}
		return list;
	});
</script>

<div class="split">
	<div class="main stack">
		{#if failure}<p class="alert" role="alert">{failure}</p>{/if}

		<section class="publish" data-group={group}>
			{#if profile.payload_count === 0}
				<h2>{t('Nothing to publish yet')}</h2>
				<p>{t('Add at least one payload first.')}</p>
				<div class="row"><a class="btn primary" href={root}>{t('Back: payloads')}</a></div>
			{:else if canPublish}
				<h2>{t('Publish version {version}', { version: nextVersion })}</h2>
				<p>
					{#if latest === null}
						{t('The draft has never been published. Only a version can be downloaded to a device.')}
					{:else}
						{t('The draft differs from version {current}. Publishing creates version {next}; from then on the links deliver it.', { current: latest, next: nextVersion })}
					{/if}
				</p>
				<div class="panel">
					<h3>{latest === null ? t('What is in it?') : t('What is different?')}</h3>
					{#if pending && pending.changes.length > 0}
						<ul class="changes">
							{#each pending.changes as change (change.title + change.change)}
								<li>
									<Tile icon={iconOf(change.title)} size={32} background="var(--tone)" />
									<span class="what">{change.title}</span>
									{#if change.change === 'changed'}
										<span class="pill warn">{t('changed: {fields}', { fields: change.lines.map((l) => l.label).join(', ') })}</span>
									{:else}
										<span class={['pill', change.change === 'added' ? 'ok' : 'warn']}>{changeWord[change.change]}</span>
									{/if}
								</li>
							{/each}
						</ul>
						{#if latest !== null}
							<button type="button" class="link" aria-expanded={details} onclick={() => (details = !details)}>
								{details ? t('Hide details') : t('Show every changed field')}
							</button>
							{#if details}<DiffDetails diff={pending} />{/if}
						{/if}
					{:else if pending}
						<p class="lede">{t('No difference.')}</p>
					{/if}
					<div class="go">
						<label class="field">
							<span class="label">{t('Note on the version (optional)')}</span>
							<input type="text" bind:value={note} maxlength="500" />
						</label>
						<button type="button" class="primary" onclick={publish} disabled={publishing}>{t('Publish version {version}', { version: nextVersion })}</button>
						<button type="button" onclick={showPreview}>{t('Preview')}</button>
					</div>
				</div>
			{:else}
				<h2>{t('Version {version} is up to date', { version: latest ?? 0 })}</h2>
				<p>{t('The draft matches the published version. As soon as you change a payload, the next version can be published here.')}</p>
				<div class="row">
					<button type="button" onclick={showPreview}>{t('Preview')}</button>
				</div>
			{/if}
		</section>

		{#if removeFirst}
			<p class="note">{t('This profile contains mail, calendar or contacts accounts. If an older version is installed on the device, remove it there before installing. Otherwise iOS may ask for the passwords.')}</p>
		{/if}

		<LinksCard profileId={profile.id} published={latest !== null} {hasVariants} variants={profile.variants} />

		{#if latest !== null}
			<section class="card">
				<header>
					<h2>{t('Without a link: download the file')}</h2>
					<p>{t('The current version {version} as a .mobileconfig, for example for AirDrop. The file contains the passwords in plain text.', { version: latest })}</p>
				</header>
				<div class="download">
					{#if hasVariants}
						<label class="field">
							<span class="label">{t('Variant')}</span>
							<select bind:value={chosen}>
								<option value="">{t('Please choose')}</option>
								{#each profile.variants as variant (variant.id)}
									<option value={variant.id} disabled={!variant.complete}>{variant.complete ? variant.name : t('{name} (values missing)', { name: variant.name })}</option>
								{/each}
							</select>
						</label>
					{/if}
					{#if download}
						<a class="btn" href={download} download>{t('Download file')}</a>
					{:else}
						<button type="button" disabled>{t('Download file')}</button>
					{/if}
				</div>
			</section>

			<section class="card">
				<header>
					<h2>{t('History')}</h2>
					<p>{t('Every published version stays as it is.')}</p>
				</header>
				<ol class="history">
					{#each profile.versions as version (version.number)}
						<li>
							<div class="entry">
								<span class="number">{version.number}</span>
								<span class="about">
									{#if version.note}<span>{version.note}</span>{/if}
									<span class="when">{[formatTime(version.published_at), version.published_by].filter(Boolean).join(' · ')}</span>
								</span>
								{#if version.number === latest}<span class="pill ok">{t('current')}</span>{/if}
								{#if version.number > oldest}
									<button type="button" class="link" aria-expanded={past?.to === version.number} onclick={() => showPast(version.number)}>
										{t('What was different?')}
									</button>
								{/if}
							</div>
							{#if past?.to === version.number}
								<div class="past"><DiffDetails diff={past} /></div>
							{/if}
						</li>
					{/each}
				</ol>
			</section>
		{/if}
	</div>

	<div class="rail stack">
		<aside class="card" aria-labelledby="ready">
			<h2 id="ready">{t('Ready?')}</h2>
			<ul class="checks">
				{#each checks as check (check.text)}
					<li>
						<span class={['mark', { ok: check.ok }]} aria-hidden="true">{#if check.ok}<Icon name="check" size={14} stroke={2.2} />{:else}!{/if}</span>
						<span><span class="visually-hidden">{check.ok ? t('Done:') : t('Open:')}</span> {check.text}</span>
					</li>
				{/each}
			</ul>
			<a class="btn" href={hasVariants ? `${root}/variants` : root}>{hasVariants ? t('Back: variants') : t('Back: payloads')}</a>
		</aside>
		<aside class="card" aria-labelledby="sees">
			<h2 id="sees">{t('What the portal sees')}</h2>
			<p class="lede">{t('When which version was downloaded. Whether it was installed on the device or deleted again, it cannot tell this way.')}</p>
		</aside>
	</div>
</div>

<XmlDialog bind:preview />

<style>
	.main {
		gap: 20px;
	}
	.publish {
		display: flex;
		flex-direction: column;
		gap: 18px;
		padding: 24px;
		border-radius: 20px;
	}
	.publish h2 {
		font-size: 26px;
	}
	.publish > p {
		font-weight: 500;
	}
	.panel {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 14px;
		padding: 18px;
		border-radius: 14px;
		background: var(--surface);
	}
	.panel > :global(*) {
		max-width: 100%;
	}
	.changes {
		align-self: stretch;
		display: flex;
		flex-direction: column;
		gap: 4px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.changes li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 12px;
		min-height: 44px;
	}
	.changes .what {
		flex: 1 1 160px;
		font-weight: 600;
	}
	.changes .pill {
		white-space: normal;
	}
	.go {
		align-self: stretch;
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: 10px;
	}
	.go .field {
		flex: 1 1 260px;
	}
	.download {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: 10px;
	}
	.download .field {
		flex: 0 1 240px;
	}
	.history {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.history li + li {
		border-top: 1px solid var(--line-soft);
	}
	.entry {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 16px;
		min-height: 60px;
		padding: 8px 0;
	}
	.number {
		display: inline-flex;
		flex: none;
		align-items: center;
		justify-content: center;
		width: 36px;
		height: 36px;
		border-radius: 10px;
		background: var(--ground);
		font-family: var(--display);
		font-weight: 700;
	}
	.about {
		flex: 1 1 260px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
		font-size: 14px;
	}
	.when {
		font-size: 13px;
		color: var(--muted);
	}
	.entry .link {
		font-weight: 600;
		white-space: nowrap;
	}
	.past {
		display: flex;
		flex-direction: column;
		gap: 14px;
		padding: 4px 0 18px;
	}
	.checks {
		display: flex;
		flex-direction: column;
		gap: 12px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.checks li {
		display: flex;
		align-items: flex-start;
		gap: 10px;
		font-size: 14px;
	}
	.mark {
		display: inline-flex;
		flex: none;
		align-items: center;
		justify-content: center;
		width: 24px;
		height: 24px;
		border-radius: 50%;
		background: var(--warn-bg);
		color: var(--warn);
		font-weight: 700;
	}
	.mark.ok {
		background: var(--ok-bg);
		color: var(--ok);
	}
</style>
