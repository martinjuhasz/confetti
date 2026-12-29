import { api, ApiError, type User } from '#lib';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ fetch }) => {
	try {
		return { users: await api<User[]>('/users', undefined, fetch), denied: false };
	} catch (e) {
		if (e instanceof ApiError && (e.status === 401 || e.status === 403)) {
			return { users: [] as User[], denied: true };
		}
		throw e;
	}
};
