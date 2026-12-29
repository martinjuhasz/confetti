<script lang="ts">
	import { api, send, type Grant } from '#lib';

	let { profileId }: { profileId: number } = $props();
	const base = $derived(`/profiles/${profileId}/grants`);

	let grants = $state<Grant[]>([]);
	let failure = $state('');

	async function load() {
		try {
			grants = await api<Grant[]>(base);
		} catch (e) {
			failure = e instanceof Error ? e.message : 'Freigaben konnten nicht geladen werden.';
		}
	}
	$effect(() => {
		void base;
		load();
	});

	async function toggle(grant: Grant, granted: boolean) {
		failure = '';
		const ids = grants.filter((g) => (g.user_id === grant.user_id ? granted : g.granted)).map((g) => g.user_id);
		try {
			grants = await send<Grant[]>('PUT', base, { user_ids: ids });
		} catch (e) {
			failure = e instanceof Error ? e.message : 'Speichern fehlgeschlagen.';
			await load();
		}
	}
</script>

<section class="card">
	<h2>Freigaben für Leser</h2>
	<p class="muted">
		Freigegebene Leser sehen das Profil nach der Anmeldung und können die neueste Version selbst laden. Ändern
		können sie nichts.
	</p>
	{#if failure}<p class="error" role="alert">{failure}</p>{/if}
	{#if grants.length === 0}
		<p class="muted">Noch hat sich kein Leser angemeldet. Leser erscheinen hier nach ihrer ersten Anmeldung.</p>
	{:else}
		{#each grants as grant (grant.user_id)}
			<label class="check">
				<input
					type="checkbox"
					checked={grant.granted || grant.all_profiles}
					disabled={grant.all_profiles}
					onchange={(e) => toggle(grant, e.currentTarget.checked)}
				/>
				<span>
					{grant.name}
					{#if grant.email}<span class="muted">({grant.email})</span>{/if}
					{#if grant.all_profiles}<span class="tag">sieht alle Profile</span>{/if}
				</span>
			</label>
		{/each}
		<p class="help">Wer alle Profile sehen darf, stellst du unter <a href="/nutzer">Nutzer</a> ein.</p>
	{/if}
</section>
