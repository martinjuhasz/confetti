<script lang="ts">
	import '../app.css';
	import favicon from '#lib/assets/favicon.svg';
	import { page } from '$app/state';
	import { t } from '#lib/i18n.js';
	import Logo from '#lib/ui/Logo.svelte';
	import ThemeSwitch from '#lib/ui/ThemeSwitch.svelte';
	import Tile from '#lib/ui/Tile.svelte';
	import { accents, tilts } from '#lib/groups.js';
	import type { IconName } from '#lib/groups.js';
	import type { LayoutProps } from './$types';

	let { data, children }: LayoutProps = $props();

	const loginErrors: Record<string, string> = {
		login: t('Sign-in was rejected or has expired. Please try again.'),
		access: t('Your account has no access to conf:etti. Only members of the permitted group have access.'),
		provider: t('The sign-in service is currently unreachable.')
	};
	const loginError = $derived(loginErrors[page.url.searchParams.get('error') ?? '']);
	const loginHref = $derived(
		`/auth/login?return_to=${encodeURIComponent(page.url.pathname === '/' ? '/' : page.url.pathname)}`
	);

	let loggingOut = $state(false);
	async function logout() {
		loggingOut = true;
		await fetch('/auth/logout', { method: 'POST' }).catch(() => {});
		location.href = '/';
	}

	// A single profile belongs to the “Profiles” menu item.
	const isCurrent = (href: string) =>
		href === '/' ? page.url.pathname === '/' || page.url.pathname.startsWith('/profile/') : page.url.pathname === href;

	const nav = [
		{ href: '/', label: t('Profiles') },
		{ href: '/tokens', label: t('API tokens') }
	];

	const loginTiles: IconName[] = ['accounts', 'network', 'certificates', 'device', 'other'];
</script>

<svelte:head>
	<link rel="icon" href={favicon} />
	<title>conf:etti</title>
</svelte:head>

{#if data.user}
	<header>
		<a class="brand" href="/" aria-label="conf:etti"><Logo /></a>
		<nav aria-label={t('Main navigation')}>
			{#each nav as item (item.href)}
				<a href={item.href} aria-current={isCurrent(item.href) ? 'page' : undefined}>{item.label}</a>
			{/each}
		</nav>
		<div class="who">
			<span>{t('Signed in as {name}', { name: data.user.name })}</span>
			<ThemeSwitch />
			<button type="button" class="small" onclick={logout} disabled={loggingOut}>{t('Sign out')}</button>
		</div>
	</header>
	<main>{@render children()}</main>
{:else}
	<div class="login">
		<main>
			<span class="tiles">
				{#each loginTiles as icon, i (icon)}
					<Tile {icon} size={52} tilt={[-8, 6, -4, 9, -6][i]} background={accents[i]} colour={i === 4 ? 'var(--on-pastel)' : '#fff'} />
				{/each}
			</span>
			<h1 aria-label="conf:etti"><Logo size={56} /></h1>
			<p class="tagline">{t('Configuration profiles for iPhone and iPad')}</p>
			{#if data.unreachable}
				<p class="alert" role="alert">{t('The service is not responding. Please reload the page later.')}</p>
			{:else}
				{#if loginError}<p class="alert" role="alert">{loginError}</p>{/if}
				<a class="btn primary" href={loginHref} data-sveltekit-reload>{t('Sign in')}</a>
			{/if}
		</main>
	</div>
{/if}

<style>
	header {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px 32px;
		padding: 16px 40px;
		background: var(--surface);
		border-bottom: 1px solid var(--line);
	}
	.brand {
		text-decoration: none;
	}
	nav {
		display: flex;
		gap: 4px;
		flex: 1;
	}
	nav a {
		padding: 10px 14px;
		border-radius: 10px;
		color: var(--muted);
		font-weight: 500;
		text-decoration: none;
		white-space: nowrap;
	}
	nav a:hover {
		color: var(--ink);
	}
	nav a[aria-current='page'] {
		background: var(--fill);
		color: var(--ink);
		font-weight: 600;
	}
	.who {
		display: flex;
		align-items: center;
		gap: 12px;
		font-size: 14px;
		color: var(--muted);
	}
	header + main {
		max-width: 1200px;
		margin: 0 auto;
		padding: 36px 40px 56px;
		box-sizing: border-box;
		display: flex;
		flex-direction: column;
		gap: 28px;
	}
	@media (max-width: 640px) {
		header {
			padding: 12px 20px;
		}
		header + main {
			padding: 24px 20px 40px;
		}
		.who span {
			display: none;
		}
	}

	.login {
		min-height: 100vh;
		min-height: 100dvh;
		box-sizing: border-box;
		display: flex;
		align-items: center;
		justify-content: center;
		padding: 40px 24px;
	}
	.login main {
		width: 100%;
		max-width: 460px;
		box-sizing: border-box;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 22px;
		padding: 48px 36px;
		text-align: center;
		background: var(--surface);
		border: 1px solid var(--line);
		border-radius: 28px;
	}
	.tiles {
		display: flex;
		gap: 10px;
	}
	.tagline {
		font-size: 17px;
		color: var(--muted);
	}
	.login .alert {
		width: 100%;
		box-sizing: border-box;
		text-align: left;
	}
	.login .btn {
		width: 100%;
		min-height: 52px;
		font-size: 17px;
	}
	@media (max-width: 420px) {
		.login main {
			padding: 36px 20px;
		}
		.tiles {
			gap: 6px;
			transform: scale(0.85);
		}
	}
</style>
