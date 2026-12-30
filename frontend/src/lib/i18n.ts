import { de } from './de';

/**
 * Localisation of the interface. Texts are written in English in the code and passed through `t`;
 * the German ones live in `de.ts`. The language is one setting of the whole instance (`CONFETTI_LANG`),
 * read from `/api/meta` before the first page renders.
 */
export type Lang = 'en' | 'de';

let lang: Lang = 'en';

export function setLang(code: string) {
	lang = code === 'de' ? 'de' : 'en';
	document.documentElement.lang = lang;
}

export const currentLang = () => lang;

/** Locale for dates and numbers. */
export const locale = () => (lang === 'de' ? 'de-DE' : 'en-GB');

/** The text in the language of the instance, with `{name}` placeholders filled in. */
export function t(text: string, args?: Record<string, string | number>): string {
	const translated = lang === 'de' ? (de[text] ?? text) : text;
	if (!args) return translated;
	return translated.replace(/\{(\w+)\}/g, (whole, name: string) => (name in args ? String(args[name]) : whole));
}
