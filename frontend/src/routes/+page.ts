import { api, type ProfileSummary, type SharedProfile } from '#lib';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ fetch, parent }) => {
	const { user } = await parent();
	const none = { profiles: [] as ProfileSummary[], shared: [] as SharedProfile[] };
	if (!user) return none;
	// Admins verwalten Profile; Leser sehen, was für sie freigegeben und veröffentlicht ist.
	if (user.role === 'admin') return { ...none, profiles: await api<ProfileSummary[]>('/profiles', undefined, fetch) };
	return { ...none, shared: await api<SharedProfile[]>('/shared', undefined, fetch) };
};
