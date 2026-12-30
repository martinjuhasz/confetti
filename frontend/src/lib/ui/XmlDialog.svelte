<script lang="ts">
	import { t } from '#lib/i18n.js';

	/** The profile as the device will get it, in a dialog. `null` closes it. */
	let { preview = $bindable() }: { preview: { title: string; xml: string } | null } = $props();

	let dialog = $state<HTMLDialogElement>();
	$effect(() => {
		if (preview && !dialog?.open) dialog?.showModal();
		else if (!preview && dialog?.open) dialog.close();
	});
</script>

<dialog bind:this={dialog} onclose={() => (preview = null)} aria-labelledby="xml-title">
	{#if preview}
		<div class="head">
			<h2 id="xml-title">{preview.title}</h2>
			<button type="button" class="small" onclick={() => (preview = null)}>{t('Close')}</button>
		</div>
		<p class="lede">{t('Passwords are redacted, files only named.')}</p>
		<pre class="xml">{preview.xml}</pre>
	{/if}
</dialog>

<style>
	dialog {
		width: min(860px, calc(100vw - 32px));
		max-height: calc(100dvh - 48px);
		box-sizing: border-box;
		padding: 24px;
		border: 0;
		border-radius: 20px;
		background: var(--surface);
		color: var(--ink);
	}
	dialog[open] {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	dialog::backdrop {
		background: rgb(27 27 40 / 0.45);
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
	}
	pre {
		flex: 1;
		min-height: 0;
		overflow: auto;
	}
</style>
