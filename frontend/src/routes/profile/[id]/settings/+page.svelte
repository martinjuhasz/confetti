<script lang="ts">
	import { untrack } from 'svelte';
	import { goto, invalidateAll } from '$app/navigation';
	import { send, type Profile } from '#lib';
	import { t } from '#lib/i18n.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const profile = $derived(data.profile!);
	const base = $derived(`/profiles/${profile.id}`);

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

	const stored = () => ({
		description: profile.description,
		organization: profile.organization,
		removal_date: profile.removal_date ?? '',
		consent_text: profile.consent_text
	});
	let form = $state(stored());
	// After switching to another profile (for example after duplicating), refill the inputs.
	const profileId = $derived(profile.id);
	$effect(() => {
		void profileId;
		untrack(() => (form = stored()));
	});
	const tomorrow = new Date(Date.now() + 86_400_000).toISOString().slice(0, 10);
	const changed = $derived(JSON.stringify(form) !== JSON.stringify(stored()));
	const save = (event: SubmitEvent) => {
		event.preventDefault();
		return act(async () => {
			await send('PUT', base, { name: profile.name, ...form });
			await invalidateAll();
			form = stored();
		}, t('Saved.'));
	};

	const duplicate = () =>
		act(async () => {
			const copy = await send<Profile>('POST', `${base}/duplicate`);
			await goto(`/profile/${copy.id}?new`);
		});
	const setArchived = (archived: boolean) => act(() => send('POST', `${base}/archive`, { archived }));
	const remove = () =>
		confirm(t('Delete this profile permanently?')) &&
		act(async () => {
			await send('DELETE', base);
			await goto('/');
		});
</script>

<div class="page">
	{#if failure}<p class="alert" role="alert">{failure}</p>{/if}

	<section class="card">
		<header>
			<h2>{t('General')}</h2>
			<p>{t('What the device shows about the profile. A change here is part of the draft and reaches devices with the next version.')}</p>
		</header>
		<form onsubmit={save}>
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
			<label class="field date">
				<span class="label">{t('Remove automatically on')}</span>
				<input type="date" bind:value={form.removal_date} min={tomorrow} />
				<span class="help">{t('On this day the device deletes the profile together with its accounts and settings. Leave empty to keep it.')}</span>
			</label>
			<label class="field">
				<span class="label">{t('Identifier')}</span>
				<input type="text" value={profile.identifier} readonly />
				<span class="help">{t('Stays the same forever, so that a new version replaces the old one on the device.')}</span>
			</label>
			<div class="row">
				<button type="submit" class="primary" disabled={!changed}>{t('Save')}</button>
				<span class="muted" role="status">{notice}</span>
			</div>
		</form>
	</section>

	<section class="card">
		<header>
			<h2>{t('This profile')}</h2>
			<p>
				{t('Duplicating copies the draft including passwords into an independent profile.')}
				{#if profile.versions.length > 0}{t('A published profile can be archived but not deleted.')}{/if}
			</p>
		</header>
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
	</section>
</div>

<style>
	.page {
		width: 100%;
		max-width: 720px;
		display: flex;
		flex-direction: column;
		gap: 20px;
	}
	form {
		display: flex;
		flex-direction: column;
		gap: 18px;
	}
	.date input {
		max-width: 220px;
	}
</style>
