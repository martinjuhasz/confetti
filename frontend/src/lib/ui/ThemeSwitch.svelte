<script lang="ts">
	import { t } from '#lib/i18n.js';

	/** Light, dark, or whatever the system says. The choice stays in this browser; app.html applies it before the
	 * first paint. */
	type Theme = 'system' | 'light' | 'dark';
	const order: Theme[] = ['system', 'light', 'dark'];
	const labels: Record<Theme, string> = {
		system: t('Appearance: system'),
		light: t('Appearance: light'),
		dark: t('Appearance: dark')
	};

	const stored = typeof localStorage === 'undefined' ? null : localStorage.getItem('theme');
	let theme = $state<Theme>(stored === 'light' || stored === 'dark' ? stored : 'system');

	function next() {
		theme = order[(order.indexOf(theme) + 1) % order.length];
		if (theme === 'system') {
			localStorage.removeItem('theme');
			delete document.documentElement.dataset.theme;
		} else {
			localStorage.setItem('theme', theme);
			document.documentElement.dataset.theme = theme;
		}
	}
</script>

<button type="button" class="small" onclick={next} title={t('Switch between system, light and dark')}>{labels[theme]}</button>
