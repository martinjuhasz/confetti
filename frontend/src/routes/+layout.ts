import { api, ApiError, type User } from '#lib';
import type { LayoutLoad } from './$types';

export const ssr = false;
export const prerender = false;

export const load: LayoutLoad = async ({ fetch }) => {
	try {
		return { user: await api<User>('/me', undefined, fetch), unreachable: false };
	} catch (e) {
		// 401 heißt schlicht "nicht angemeldet"; alles andere ist ein Ausfall des Dienstes.
		return { user: null, unreachable: !(e instanceof ApiError && e.status === 401) };
	}
};
