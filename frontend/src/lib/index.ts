export type Role = 'admin' | 'reader';

export interface User {
	id: number;
	name: string;
	email: string | null;
	role: Role;
	/** Unix-Sekunden */
	last_login_at: number;
	/** Leser: sieht alle Profile statt nur einzeln freigegebener. */
	all_profiles: boolean;
}

export const roleLabel: Record<Role, string> = { admin: 'Admin', reader: 'Leser' };

export type FieldInput =
	| { type: 'text'; format: 'plain' | 'host' | 'http_url' | 'url' | 'email'; max: number }
	| { type: 'number'; min: number; max: number }
	| { type: 'bool' }
	| { type: 'select'; options: [value: string, label: string][] }
	| { type: 'secret'; min: number; max: number }
	| { type: 'file'; format: string; accept: string; max_bytes: number; secret: boolean }
	| { type: 'list'; format: string; max_items: number }
	/** Verweis auf einen anderen Inhalt desselben Profils, gespeichert als dessen UUID. */
	| { type: 'ref'; kinds: string[] };

export interface FieldSpec {
	key: string;
	label: string;
	help: string | null;
	/** Zwischenüberschrift, die vor diesem Feld beginnt. */
	group: string | null;
	input: FieldInput;
	required: boolean;
	default: string | number | boolean | null;
	/** Nur sichtbar, wenn das genannte Feld einen der Werte hat. */
	show_if: [field: string, values: string[]] | null;
	multiline: boolean;
}

export interface KindSpec {
	id: string;
	label: string;
	/** Gruppe in der Auswahl der Arten. */
	category: string;
	notice: string | null;
	summary: string;
	fields: FieldSpec[];
}

export interface StoredFile {
	name: string;
	/** Base64; fehlt bei geheimen Dateien. */
	data?: string;
}

export interface Payload {
	id: number;
	uuid: string;
	kind: string;
	title: string;
	fields: Record<string, string | number | boolean | string[] | StoredFile>;
	/** Namen der gespeicherten Geheimnisse; die Werte gibt der Dienst nicht heraus. */
	secrets: string[];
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
	/** JJJJ-MM-TT; an diesem Tag entfernt das Gerät das Profil von selbst. */
	removal_date: string | null;
	consent_text: string;
	identifier: string;
	draft_dirty: boolean;
	archived: boolean;
	updated_at: number;
	payload_count: number;
	latest_version: number | null;
	published_at: number | null;
}

/** Ein Platzhalter `{{key}}`, der je Person einen eigenen Wert bekommt. */
export interface Variable {
	key: string;
	label: string;
	secret: boolean;
}

/** Eine Person mit ihren Werten für die Platzhalter. */
export interface Variant {
	id: number;
	name: string;
	values: Record<string, string>;
	/** Schlüssel der gespeicherten geheimen Werte; die Werte gibt der Dienst nicht heraus. */
	secrets: string[];
	/** Für jeden Platzhalter ist ein Wert da. */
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
	/** Ältere Seite; `null`, wenn es keine gibt. */
	from: number | null;
	/** Neuere Seite; `null` ist der Entwurf. */
	to: number | null;
	changes: DiffChange[];
}

export interface ImportResult {
	profile: Profile;
	imported: { title: string; mode: 'form' | 'raw' }[];
	/** Kennung und UUID des Originals übernommen: Das Profil ersetzt am Gerät das bisherige. */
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
	/** Person, deren Werte der Link ausliefert. */
	person: string | null;
	status: LinkStatus;
}

/** Antwort beim Anlegen: Adresse und QR-Code gibt es nur dieses eine Mal. */
export interface CreatedLink {
	link: DownloadLink;
	url: string;
	qr_svg: string;
}

export interface Grant {
	user_id: number;
	name: string;
	email: string | null;
	granted: boolean;
	all_profiles: boolean;
	/** Person, deren Werte dieser Leser bekommt. */
	variant_id: number | null;
}

/** Ein Profil, das der angemeldete Nutzer laden darf. */
export interface SharedProfile {
	id: number;
	name: string;
	description: string;
	version: number;
	published_at: number;
	/** Falsch, wenn das Profil je Person ausgeliefert wird und noch keine zugeordnet ist. */
	loadable: boolean;
}

export interface AuditEntry {
	id: number;
	at: number;
	actor: string;
	profile_id: number | null;
	profile_name: string | null;
	text: string;
}

export interface FieldProblem {
	field: string;
	message: string;
}

export class ApiError extends Error {
	constructor(
		public status: number,
		message: string,
		/** Fehler je Feld bei Status 422. */
		public fields: FieldProblem[] = []
	) {
		super(message);
	}
}

/** Ruft die JSON-Schnittstelle auf. Wirft `ApiError` bei jedem Status außerhalb von 2xx. */
export async function api<T>(path: string, init?: RequestInit, fetchFn: typeof fetch = fetch): Promise<T> {
	const response = await fetchFn(`/api${path}`, init);
	if (!response.ok) {
		const body = await response.json().catch(() => null);
		throw new ApiError(response.status, body?.message ?? `Fehler ${response.status}`, body?.fields ?? []);
	}
	if (response.status === 204) return undefined as T;
	return response.json();
}

/** Ändernder Aufruf mit JSON-Körper. */
export function send<T>(method: 'POST' | 'PUT' | 'DELETE', path: string, body?: unknown): Promise<T> {
	return api<T>(path, {
		method,
		headers: body === undefined ? undefined : { 'content-type': 'application/json' },
		body: body === undefined ? undefined : JSON.stringify(body)
	});
}

export function formatTime(unixSeconds: number): string {
	return new Date(unixSeconds * 1000).toLocaleString('de-DE', { dateStyle: 'medium', timeStyle: 'short' });
}

/** Stand eines Profils in Worten. */
export function profileStatus(p: ProfileSummary): { text: string; tone: 'ok' | 'warn' | '' } {
	if (p.latest_version === null) return { text: 'Entwurf', tone: '' };
	if (p.draft_dirty) return { text: `Version ${p.latest_version}, Entwurf geändert`, tone: 'warn' };
	return { text: `Version ${p.latest_version}`, tone: 'ok' };
}

/** Liest eine Datei als Base64. */
export async function readFile(file: File): Promise<Required<StoredFile>> {
	const bytes = new Uint8Array(await file.arrayBuffer());
	let binary = '';
	for (let i = 0; i < bytes.length; i += 0x8000) {
		binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
	}
	return { name: file.name, data: btoa(binary) };
}
