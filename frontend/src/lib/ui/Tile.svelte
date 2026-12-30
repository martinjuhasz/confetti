<script lang="ts">
	import type { IconName } from '#lib/groups.js';
	import Icon from './Icon.svelte';

	interface Props {
		/** Without an icon the tile is a plain piece of confetti. */
		icon?: IconName;
		size?: number;
		/** Degrees. */
		tilt?: number;
		background?: string;
		colour?: string;
	}
	let { icon, size = 40, tilt = -6, background = 'var(--tile, var(--surface))', colour = 'var(--on-tile, var(--ink))' }: Props = $props();
</script>

<span
	class="tile"
	aria-hidden="true"
	style:width="{size}px"
	style:height="{size}px"
	style:border-radius="{Math.round(size * 0.28)}px"
	style:background
	style:color={colour}
	style:transform="rotate({tilt}deg)"
>
	{#if icon}<Icon name={icon} size={Math.round(size * 0.52)} />{/if}
</span>

<style>
	.tile {
		display: inline-flex;
		flex: none;
		align-items: center;
		justify-content: center;
	}
</style>
