import { locale, t } from './i18n';

export interface User {
	id: number;
	name: string;
	email: string | null;
	/** Unix seconds */
	last_login_at: number;
}

export type FieldInput =
	| { type: 'text'; format: 'plain' | 'host' | 'http_url' | 'url' | 'email' | 'subject'; max: number }
	| { type: 'number'; min: number; max: number }
	| { type: 'bool' }
	| { type: 'select'; options: [value: string, label: string][] }
	| { type: 'secret'; min: number; max: number }
	| { type: 'file'; format: string; accept: string; max_bytes: number; secret: boolean }
	| { type: 'list'; format: string; max_items: number }
	/** Reference to another payload of the same profile, stored as its UUID. */
	| { type: 'ref'; kinds: string[] };

export interface FieldSpec {
	key: string;
	label: string;
	help: string | null;
	/** Subheading that starts before this field. */
	group: string | null;
	input: FieldInput;
	required: boolean;
	/** Rarely needed; shown under “Advanced”. */
	advanced: boolean;
	default: string | number | boolean | null;
	/** Only visible if the named field has one of the values. */
	show_if: [field: string, values: string[]] | null;
	/** The file can be fetched from the address in the named field. */
	fetch_from: string | null;
	multiline: boolean;
}

export interface KindSpec {
	id: string;
	label: string;
	/** Group in the list of kinds. */
	category: string;
	/** The same group as a fixed word: `accounts`, `network`, `certificates`, `device` or `other`. */
	group: string;
	notice: string | null;
	summary: string;
	fields: FieldSpec[];
}

export interface StoredFile {
	name: string;
	/** Base64; absent for secret files. */
	data?: string;
}

/** The icon of a website, as `/web-clip-icon` answers. */
export interface FetchedIcon {
	name: string;
	/** The PNG in Base64. */
	data: string;
	/** Where the icon was found. */
	source: string;
	width: number;
	height: number;
}

export interface Payload {
	id: number;
	uuid: string;
	kind: string;
	title: string;
	fields: Record<string, string | number | boolean | string[] | StoredFile>;
	/** Names of the stored secrets; the service never returns their values. */
	secrets: string[];
	/** Placeholders the payload uses, also those inside its secrets. */
	placeholders: string[];
}

export interface PayloadBody {
	kind: string;
	fields: Record<string, unknown>;
	secrets: Record<string, unknown>;
}

export interface Version {
	number: number;
	note: string;
	published_at: number;
	published_by: string | null;
}

export interface ProfileSummary {
	id: number;
	name: string;
	description: string;
	organization: string;
	/** YYYY-MM-DD; on this day the device removes the profile on its own. */
	removal_date: string | null;
	consent_text: string;
	identifier: string;
	draft_dirty: boolean;
	archived: boolean;
	updated_at: number;
	payload_count: number;
	latest_version: number | null;
	published_at: number | null;
	/** Kinds of the payloads, in their order. */
	kinds: string[];
	variant_count: number;
	/** Links that still deliver. */
	link_count: number;
}

/** A placeholder `{{key}}` that gets its own value per variant. */
export interface Variable {
	key: string;
	label: string;
	secret: boolean;
}

/** A variant of the profile: one set of values for the placeholders, for example per person or device. */
export interface Variant {
	id: number;
	name: string;
	values: Record<string, string>;
	/** Keys of the stored secret values; the service never returns the values. */
	secrets: string[];
	/** There is a value for every placeholder. */
	complete: boolean;
}

export interface Profile extends ProfileSummary {
	payloads: Payload[];
	versions: Version[];
	variables: Variable[];
	variants: Variant[];
}

export interface DiffLine {
	label: string;
	before: string | null;
	after: string | null;
}

export interface DiffChange {
	title: string;
	change: 'added' | 'removed' | 'changed';
	lines: DiffLine[];
}

export interface Diff {
	/** Older side; `null` if there is none. */
	from: number | null;
	/** Newer side; `null` is the draft. */
	to: number | null;
	changes: DiffChange[];
}

export interface ImportResult {
	profile: Profile;
	imported: { title: string; mode: 'form' | 'raw' }[];
	/** Identifier and UUID taken over from the original: on the device the profile replaces the previous one. */
	kept_identity: boolean;
}

export type LinkStatus = 'active' | 'expired' | 'revoked' | 'used';

export interface DownloadLink {
	id: number;
	label: string;
	single_use: boolean;
	created_at: number;
	expires_at: number;
	use_count: number;
	last_used_at: number | null;
	last_version: number | null;
	/** Name of the variant whose values the link delivers. */
	variant: string | null;
	status: LinkStatus;
}

/** Response on creation: the URL and the QR code are only available this one time. */
export interface CreatedLink {
	link: DownloadLink;
	url: string;
	qr_svg: string;
}

export interface ApiToken {
	id: number;
	name: string;
	created_by: string;
	created_at: number;
	last_used_at: number | null;
}

export interface FieldProblem {
	field: string;
	message: string;
}

export class ApiError extends Error {
	constructor(
		public status: number,
		message: string,
		/** Per-field errors for status 422. */
		public fields: FieldProblem[] = []
	) {
		super(message);
	}
}

/** Calls the JSON API. Throws `ApiError` for any status outside 2xx. */
export async function api<T>(path: string, init?: RequestInit, fetchFn: typeof fetch = fetch): Promise<T> {
	const response = await fetchFn(`/api${path}`, init);
	if (!response.ok) {
		const body = await response.json().catch(() => null);
		throw new ApiError(response.status, body?.message ?? t('Error {status}', { status: response.status }), body?.fields ?? []);
	}
	if (response.status === 204) return undefined as T;
	return response.json();
}

/** Mutating call with a JSON body. */
export function send<T>(method: 'POST' | 'PUT' | 'DELETE', path: string, body?: unknown): Promise<T> {
	return api<T>(path, {
		method,
		headers: body === undefined ? undefined : { 'content-type': 'application/json' },
		body: body === undefined ? undefined : JSON.stringify(body)
	});
}

export function formatTime(unixSeconds: number): string {
	return new Date(unixSeconds * 1000).toLocaleString(locale(), { dateStyle: 'medium', timeStyle: 'short' });
}

export function formatDate(unixSeconds: number): string {
	return new Date(unixSeconds * 1000).toLocaleDateString(locale(), { dateStyle: 'medium' });
}

/** State of a profile in words. */
export function profileStatus(p: ProfileSummary): { text: string; tone: 'ok' | 'warn' | '' } {
	if (p.archived) return { text: t('Archived'), tone: '' };
	if (p.latest_version === null) return { text: t('Never published'), tone: '' };
	if (p.draft_dirty) return { text: t('Draft changed'), tone: 'warn' };
	return { text: t('Published'), tone: 'ok' };
}

/** Reads a file as Base64. */
export async function readFile(file: File): Promise<Required<StoredFile>> {
	const bytes = new Uint8Array(await file.arrayBuffer());
	let binary = '';
	for (let i = 0; i < bytes.length; i += 0x8000) {
		binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
	}
	return { name: file.name, data: btoa(binary) };
}
