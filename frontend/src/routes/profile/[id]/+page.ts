import { api, ApiError, type KindSpec, type Profile } from '#lib';
import { t } from '#lib/i18n.js';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ fetch, params }) => {
	try {
		const [profile, kinds] = await Promise.all([
			api<Profile>(`/profiles/${params.id}`, undefined, fetch),
			api<KindSpec[]>('/payload-kinds', undefined, fetch)
		]);
		return { profile, kinds, problem: null };
	} catch (e) {
		if (e instanceof ApiError && [401, 403, 404, 400].includes(e.status)) {
			return {
				profile: null,
				kinds: [] as KindSpec[],
				problem: e.status === 404 || e.status === 400 ? t('This profile does not exist.') : t('Please sign in.')
			};
		}
		throw e;
	}
};
