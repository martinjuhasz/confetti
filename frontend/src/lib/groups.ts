import type { KindSpec } from './index';

/** The five groups of payload kinds. Each has its colour and its icon; a profile takes the colour of its first payload. */
export type Group = 'accounts' | 'network' | 'certificates' | 'device' | 'other';

export const groups: Group[] = ['accounts', 'network', 'device', 'certificates', 'other'];

export type IconName = Group | 'plus' | 'check' | 'down' | 'up';

const known = new Set<string>(groups);

export const groupOf = (kind: Pick<KindSpec, 'group'> | undefined): Group =>
	kind && known.has(kind.group) ? (kind.group as Group) : 'other';

/** The light tone of this group, for a small piece. A whole card takes `data-group` instead, see app.css. */
export const groupColour = (group: Group) => `var(--g-${group})`;

/** Strong tones for small pieces that are not tied to a group, handed out in turn. */
export const accents = ['var(--pink)', 'var(--teal)', 'var(--blue)', 'var(--violet)', 'var(--amber)'];

/** A slight turn per position, so that a row of tiles looks scattered rather than stamped. */
export const tilts = [-7, 5, -3, 8, -5];
