import { api, type ProfileSummary } from '#lib';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ fetch, parent }) => {
	const { user } = await parent();
	if (!user) return { profiles: [] as ProfileSummary[] };
	return { profiles: await api<ProfileSummary[]>('/profiles', undefined, fetch) };
};
