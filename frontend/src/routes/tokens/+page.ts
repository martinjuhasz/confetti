import { api, ApiError, type ApiToken } from '#lib';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ fetch }) => {
	try {
		return { tokens: await api<ApiToken[]>('/tokens', undefined, fetch), denied: false };
	} catch (e) {
		if (e instanceof ApiError && (e.status === 401 || e.status === 403)) {
			return { tokens: [] as ApiToken[], denied: true };
		}
		throw e;
	}
};
