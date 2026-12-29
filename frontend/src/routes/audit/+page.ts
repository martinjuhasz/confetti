import { api, ApiError, type AuditEntry } from '#lib';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ fetch, url }) => {
	const profile = url.searchParams.get('profile');
	try {
		const query = profile && /^\d+$/.test(profile) ? `?profile_id=${profile}` : '';
		return { entries: await api<AuditEntry[]>(`/audit${query}`, undefined, fetch), denied: false, filtered: !!query };
	} catch (e) {
		if (e instanceof ApiError && (e.status === 401 || e.status === 403)) {
			return { entries: [] as AuditEntry[], denied: true, filtered: false };
		}
		throw e;
	}
};
