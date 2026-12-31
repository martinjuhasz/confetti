import { api, ApiError, type User } from '#lib';
import { setLang } from '#lib/i18n.js';
import type { LayoutLoad } from './$types';

export const ssr = false;
export const prerender = false;

export const load: LayoutLoad = async ({ fetch }) => {
	let version = '';
	try {
		const meta = await api<{ lang: string; version: string }>('/meta', undefined, fetch);
		setLang(meta.lang);
		version = meta.version;
	} catch {
		// Without the language the interface stays English; whether the service is down shows below.
	}
	try {
		return { user: await api<User>('/me', undefined, fetch), version, unreachable: false };
	} catch (e) {
		// 401 simply means "not signed in"; anything else is an outage of the service.
		return { user: null, version, unreachable: !(e instanceof ApiError && e.status === 401) };
	}
};
