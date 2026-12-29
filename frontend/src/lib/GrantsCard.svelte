<script lang="ts">
	import { api, send, type Grant, type Variant } from '#lib';

	interface Props {
		profileId: number;
		/** Hat das Profil Platzhalter, braucht jeder Leser eine Person. */
		perPerson: boolean;
		variants: Variant[];
	}
	let { profileId, perPerson, variants }: Props = $props();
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

	/** Setzt Freigabe und Person eines Lesers; alle anderen bleiben, wie sie sind. */
	async function change(grant: Grant, granted: boolean, variantId: number | null = grant.variant_id) {
		failure = '';
		const next = grants.map((g) => (g.user_id === grant.user_id ? { ...g, granted, variant_id: variantId } : g));
		const chosen = next.filter((g) => g.granted);
		try {
			grants = await send<Grant[]>('PUT', base, {
				user_ids: chosen.map((g) => g.user_id),
				variants: Object.fromEntries(chosen.filter((g) => g.variant_id !== null).map((g) => [g.user_id, g.variant_id]))
			});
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
			<div class="row grant">
			<label class="check">
				<input
					type="checkbox"
					checked={grant.granted || grant.all_profiles}
					disabled={grant.all_profiles}
					onchange={(e) => change(grant, e.currentTarget.checked)}
				/>
				<span>
					{grant.name}
					{#if grant.email}<span class="muted">({grant.email})</span>{/if}
					{#if grant.all_profiles}<span class="tag">sieht alle Profile</span>{/if}
				</span>
			</label>
			{#if perPerson && grant.granted}
				<select
					aria-label={`Person für ${grant.name}`}
					value={grant.variant_id ?? ''}
					onchange={(e) => change(grant, true, e.currentTarget.value === '' ? null : Number(e.currentTarget.value))}
				>
					<option value="">Keine Person – kann nicht laden</option>
					{#each variants as variant (variant.id)}<option value={variant.id}>{variant.name}</option>{/each}
				</select>
			{/if}
			</div>
		{/each}
		{#if perPerson}
			<p class="help">
				Das Profil hat Platzhalter: Ein Leser bekommt die Werte der Person, die du ihm hier zuordnest. Wer alle
				Profile sehen darf, braucht dafür trotzdem eine einzelne Freigabe mit Person.
			</p>
		{/if}
		<p class="help">Wer alle Profile sehen darf, stellst du unter <a href="/nutzer">Nutzer</a> ein.</p>
	{/if}
</section>

<style>
	.grant {
		align-items: center;
		justify-content: space-between;
	}
	.grant select {
		width: auto;
	}
</style>
