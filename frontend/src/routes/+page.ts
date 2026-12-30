import { api, type KindSpec, type ProfileSummary } from '#lib';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ fetch, parent }) => {
	const { user } = await parent();
	if (!user) return { profiles: [] as ProfileSummary[], kinds: [] as KindSpec[] };
	const [profiles, kinds] = await Promise.all([
		api<ProfileSummary[]>('/profiles', undefined, fetch),
		api<KindSpec[]>('/payload-kinds', undefined, fetch)
	]);
	return { profiles, kinds };
};
