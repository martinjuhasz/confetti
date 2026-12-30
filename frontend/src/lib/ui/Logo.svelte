<script lang="ts">
	/** The word mark: “conf”, a pink dot above a teal diamond, “etti”. `size` is the font size in pixels. */
	let { size = 22 }: { size?: number } = $props();
	const piece = $derived(Math.max(6, Math.round(size * 0.25)));
</script>

<span class="logo" style:font-size="{size}px" style:--piece="{piece}px">conf<span class="colon" aria-hidden="true"><span class="dot"></span><span class="diamond"></span></span>etti</span>

<style>
	.logo {
		display: inline-flex;
		align-items: baseline;
		font-family: var(--display);
		font-weight: 700;
		letter-spacing: -0.02em;
		line-height: 1;
		color: var(--ink);
	}
	.colon {
		display: inline-flex;
		flex-direction: column;
		gap: calc(var(--piece) * 0.65);
		margin: 0 calc(var(--piece) * 0.5);
		align-self: center;
	}
	.dot,
	.diamond {
		width: var(--piece);
		height: var(--piece);
	}
	.dot {
		border-radius: 50%;
		background: var(--pink);
	}
	.diamond {
		border-radius: calc(var(--piece) * 0.15);
		background: var(--teal);
		transform: rotate(45deg) scale(0.92);
	}
</style>
