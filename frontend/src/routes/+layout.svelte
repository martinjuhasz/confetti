<script lang="ts">
	import '../app.css';
	import favicon from '#lib/assets/favicon.svg';
	import { roleLabel } from '#lib';
	import { page } from '$app/state';
	import type { LayoutProps } from './$types';

	let { data, children }: LayoutProps = $props();

	const loginErrors: Record<string, string> = {
		anmeldung: 'Die Anmeldung wurde abgelehnt oder ist abgelaufen. Bitte versuche es erneut.',
		anbieter: 'Der Anmeldedienst ist gerade nicht erreichbar.'
	};
	const loginError = $derived(loginErrors[page.url.searchParams.get('fehler') ?? '']);
	const loginHref = $derived(
		`/auth/login?return_to=${encodeURIComponent(page.url.pathname === '/' ? '/' : page.url.pathname)}`
	);

	let loggingOut = $state(false);
	async function logout() {
		loggingOut = true;
		await fetch('/auth/logout', { method: 'POST' }).catch(() => {});
		location.href = '/';
	}

	// Ein einzelnes Profil gehört zum Menüpunkt „Profile“.
	const isCurrent = (href: string) =>
		href === '/' ? page.url.pathname === '/' || page.url.pathname.startsWith('/profile/') : page.url.pathname === href;

	const nav = $derived([
		{ href: '/', label: 'Profile' },
		...(data.user?.role === 'admin'
			? [
					{ href: '/nutzer', label: 'Nutzer' },
					{ href: '/protokoll', label: 'Protokoll' }
				]
			: [])
	]);
</script>

<svelte:head>
	<link rel="icon" href={favicon} />
	<title>Mopo</title>
</svelte:head>

{#if data.user}
	<header>
		<a class="brand" href="/"><img src={favicon} alt="" width="24" height="24" />Mopo</a>
		<nav aria-label="Hauptnavigation">
			{#each nav as item (item.href)}
				<a href={item.href} aria-current={isCurrent(item.href) ? 'page' : undefined}>{item.label}</a>
			{/each}
		</nav>
		<div class="who">
			<span class="name">{data.user.name}</span>
			<span class={['badge', { admin: data.user.role === 'admin' }]}>{roleLabel[data.user.role]}</span>
			<button type="button" onclick={logout} disabled={loggingOut}>Abmelden</button>
		</div>
	</header>
	<main>{@render children()}</main>
{:else}
	<main class="login">
		<img src={favicon} alt="" width="56" height="56" />
		<h1>Mopo</h1>
		<p>Konfigurationsprofile für iPhone und iPad</p>
		{#if data.unreachable}
			<p class="error" role="alert">Der Dienst antwortet nicht. Bitte lade die Seite später neu.</p>
		{:else}
			{#if loginError}<p class="error" role="alert">{loginError}</p>{/if}
			<a class="button" href={loginHref} data-sveltekit-reload>Anmelden</a>
		{/if}
	</main>
{/if}

<style>
	:global(:root) {
		color-scheme: light dark;
		--bg: #f6f7f9;
		--surface: #ffffff;
		--text: #1a1d21;
		--muted: #5c6570;
		--border: #dde1e6;
		--accent: #1f5fbf;
		--accent-text: #ffffff;
		--danger: #b3261e;
		font-family: system-ui, -apple-system, 'Segoe UI', sans-serif;
		line-height: 1.5;
	}
	@media (prefers-color-scheme: dark) {
		:global(:root) {
			--bg: #14171a;
			--surface: #1d2126;
			--text: #e8eaed;
			--muted: #9aa3ad;
			--border: #30363d;
			--accent: #6ea8ff;
			--accent-text: #0b1522;
			--danger: #ff8a80;
		}
	}
	:global(body) {
		margin: 0;
		background: var(--bg);
		color: var(--text);
	}
	:global(h1) {
		font-size: 1.5rem;
		margin: 0 0 0.5rem;
	}
	:global(a) {
		color: var(--accent);
	}
	:global(.card) {
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: 10px;
		padding: 1.25rem;
	}
	:global(.muted) {
		color: var(--muted);
	}

	header {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.5rem 1.5rem;
		padding: 0.75rem 1.25rem;
		background: var(--surface);
		border-bottom: 1px solid var(--border);
	}
	.brand {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		font-weight: 650;
		color: var(--text);
		text-decoration: none;
	}
	nav {
		display: flex;
		gap: 0.25rem;
		flex: 1;
	}
	nav a {
		padding: 0.35rem 0.7rem;
		border-radius: 6px;
		color: var(--muted);
		text-decoration: none;
	}
	nav a:hover,
	nav a[aria-current='page'] {
		color: var(--text);
		background: var(--bg);
	}
	.who {
		display: flex;
		align-items: center;
		gap: 0.6rem;
	}
	.badge {
		font-size: 0.75rem;
		padding: 0.1rem 0.5rem;
		border-radius: 999px;
		border: 1px solid var(--border);
		color: var(--muted);
	}
	.badge.admin {
		border-color: var(--accent);
		color: var(--accent);
	}
	.button {
		display: inline-block;
		border-radius: 6px;
		border: 1px solid var(--border);
		text-decoration: none;
		background: var(--accent);
		border-color: var(--accent);
		color: var(--accent-text);
		padding: 0.6rem 1.6rem;
		font-weight: 600;
	}
	main {
		max-width: 60rem;
		margin: 0 auto;
		padding: 1.5rem 1.25rem 3rem;
	}
	.login {
		min-height: 100vh;
		box-sizing: border-box;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		text-align: center;
		gap: 0.25rem;
	}
	.login p {
		margin: 0 0 1.25rem;
		color: var(--muted);
	}
	.login .error {
		color: var(--danger);
		max-width: 26rem;
	}
</style>
