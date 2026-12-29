import { api, ApiError, type User } from '#lib';
import { setLang } from '#lib/i18n.js';
import type { LayoutLoad } from './$types';

export const ssr = false;
export const prerender = false;

export const load: LayoutLoad = async ({ fetch }) => {
	try {
		setLang((await api<{ lang: string; version: string }>('/meta', undefined, fetch)).lang);
	} catch {
		// Without the language the interface stays English; whether the service is down shows below.
	}
	try {
		return { user: await api<User>('/me', undefined, fetch), unreachable: false };
	} catch (e) {
		// 401 simply means "not signed in"; anything else is an outage of the service.
		return { user: null, unreachable: !(e instanceof ApiError && e.status === 401) };
	}
};
