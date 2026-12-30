<script lang="ts">
	import { invalidateAll } from '$app/navigation';
	import { page } from '$app/state';
	import { profileStatus, send } from '#lib';
	import { t } from '#lib/i18n.js';
	import Icon from '#lib/ui/Icon.svelte';
	import type { LayoutProps } from './$types';

	let { data, children }: LayoutProps = $props();
	const profile = $derived(data.profile);
	const root = $derived(`/profile/${profile?.id}`);

	// The name is edited right in the heading and saved when the field is left.
	let name = $state('');
	let failure = $state('');
	$effect(() => {
		name = profile?.name ?? '';
	});
	async function rename() {
		if (!profile || name.trim() === profile.name) return;
		failure = '';
		if (!name.trim()) {
			name = profile.name;
			return;
		}
		try {
			await send('PUT', `/profiles/${profile.id}`, {
				name: name.trim(),
				description: profile.description,
				organization: profile.organization,
				removal_date: profile.removal_date ?? '',
				consent_text: profile.consent_text
			});
			await invalidateAll();
		} catch (e) {
			failure = e instanceof Error ? e.message : t('Saving failed.');
		}
	}
	/** A profile that was just created starts with its name selected, ready to be typed over. */
	function selectIfNew(input: HTMLInputElement) {
		if (page.url.searchParams.has('new')) {
			input.focus();
			input.select();
		}
	}

	const steps = $derived.by(() => {
		if (!profile) return [];
		const variantsDone = profile.variables.length === 0 || (profile.variants.length > 0 && profile.variants.every((v) => v.complete));
		return [
			{ href: root, label: t('Payloads and placeholders'), done: profile.payload_count > 0 },
			{ href: `${root}/variants`, label: t('Variants'), done: profile.payload_count > 0 && variantsDone },
			{ href: `${root}/publish`, label: t('Publish'), done: profile.latest_version !== null && !profile.draft_dirty }
		];
	});
	const settings = $derived(page.url.pathname === `${root}/settings`);
</script>

<a class="back" href="/">← {t('All profiles')}</a>

{#if !profile}
	<p class="alert" role="alert">{data.problem}</p>
{:else}
	{const status = $derived(profileStatus(profile))}
	<div class="head">
		<label class="field name">
			<span class="label">{t('Name of the profile')}</span>
			<input
				type="text"
				bind:value={name}
				maxlength="100"
				onchange={rename}
				onkeydown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
				{@attach selectIfNew}
			/>
		</label>
		<span class="state">
			<span class={['pill', status.tone]}>{status.text}</span>
			<a href={`${root}/settings`} aria-current={settings ? 'page' : undefined}>{t('Settings')}</a>
		</span>
	</div>
	{#if failure}<p class="alert" role="alert">{failure}</p>{/if}

	<nav aria-label={t('Steps')}>
		<ol>
			{#each steps as step, i (step.href)}
				{const current = $derived(page.url.pathname === step.href)}
				<li>
					<a href={step.href} aria-current={current ? 'step' : undefined} class={{ done: step.done && !current }}>
						<span class="number">{#if step.done && !current}<Icon name="check" size={14} stroke={2.2} />{:else}{i + 1}{/if}</span>
						{step.label}
					</a>
				</li>
			{/each}
		</ol>
	</nav>

	{@render children()}
{/if}

<style>
	.back {
		align-self: flex-start;
		font-size: 14px;
		font-weight: 500;
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: 14px 20px;
	}
	.name {
		flex: 1 1 360px;
	}
	.name input {
		min-height: 60px;
		border-radius: 14px;
		font-family: var(--display);
		font-size: clamp(22px, 4vw, 28px);
		font-weight: 700;
	}
	.state {
		display: flex;
		align-items: center;
		gap: 16px;
		min-height: 60px;
		font-size: 14px;
		font-weight: 500;
	}
	.state a[aria-current] {
		color: var(--ink);
		font-weight: 600;
		text-decoration: none;
	}
	ol {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 28px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li a {
		display: flex;
		align-items: center;
		gap: 10px;
		min-height: 44px;
		font-weight: 600;
		color: var(--muted);
		text-decoration: none;
	}
	li a:hover,
	li a[aria-current],
	li a.done {
		color: var(--ink);
	}
	.number {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 30px;
		height: 30px;
		box-sizing: border-box;
		border-radius: 50%;
		border: 2px solid var(--line-strong);
		background: var(--surface);
		font-size: 14px;
	}
	a[aria-current] .number {
		border-color: var(--ink);
	}
	a.done .number {
		border-color: var(--ink);
		background: var(--ink);
		color: var(--on-ink);
	}
</style>
