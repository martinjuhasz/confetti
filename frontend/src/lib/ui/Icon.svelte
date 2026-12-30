<script lang="ts">
	import type { IconName } from '#lib/groups.js';

	let { name, size = 16, stroke = 1.8 }: { name: IconName; size?: number; stroke?: number } = $props();

	const paths: Record<IconName, string> = {
		accounts: 'M2.5 4.5h11v7h-11z M2.5 5l5.5 4 5.5-4',
		network: 'M2.5 6.5a8 8 0 0 1 11 0 M4.8 9a4.6 4.6 0 0 1 6.4 0 M8 11.8h.01',
		certificates: 'M8 2l5 2v4c0 3-2.2 5-5 6-2.8-1-5-3-5-6V4z M5.8 8l1.6 1.6L10.4 6.6',
		device: 'M5 2h6a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1z M7.2 11.8h1.6',
		other: 'M6 5L3 8l3 3 M10 5l3 3-3 3',
		plus: 'M8 3v10M3 8h10',
		check: 'M3.5 8.5l3 3 6-7',
		down: 'M4 6l4 4 4-4',
		up: 'M4 10l4-4 4 4'
	};
</script>

<svg aria-hidden="true" width={size} height={size} viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width={stroke} stroke-linecap="round" stroke-linejoin="round"><path d={paths[name]} /></svg>

<style>
	svg {
		flex: none;
		display: block;
	}
</style>
