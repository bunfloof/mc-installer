import type { FileKind, ListedEntry } from './schemas.ts';

// nothing here talks to the server, it just works out which boxes are ticked. what gets sent is exactly the ticked names

export const KIND_ORDER: FileKind[] = ['software', 'mods', 'world', 'settings', 'logs', 'other'];

export const KIND_LABEL: Record<FileKind, { title: string; hint: string }> = {
  software: {
    title: 'Old server software',
    hint: 'The server program that is being replaced: jars, libraries, start scripts.',
  },
  mods: {
    title: 'Mods, plugins and their settings',
    hint: 'Made for the software that is on the server now.',
  },
  world: {
    title: 'Worlds',
    hint: 'Your maps and everything built in them.',
  },
  settings: {
    title: 'Server settings and player lists',
    hint: 'server.properties, operators, whitelist, bans.',
  },
  logs: {
    title: 'Logs and crash reports',
    hint: 'Only needed to look into a past problem.',
  },
  other: {
    title: 'Everything else',
    hint: 'Files the installer does not recognise.',
  },
};

export type Preset = 'suggested' | 'keep' | 'everything' | 'custom';

export function tickable(entries: ListedEntry[]): ListedEntry[] { // entries that get a box, i.e. ones the install doesn't replace by itself
  return entries.filter((entry) => !entry.replaced);
}

export function selectionFor(entries: ListedEntry[], preset: Exclude<Preset, 'custom'>): Set<string> {
  const boxes = tickable(entries);
  switch (preset) {
    case 'keep':
      return new Set();
    case 'everything':
      return new Set(boxes.map((entry) => entry.name));
    default:
      return new Set(boxes.filter((entry) => entry.suggested).map((entry) => entry.name));
  }
}

function sameSet(a: Set<string>, b: Set<string>): boolean {
  if (a.size !== b.size) return false;
  for (const name of a) if (!b.has(name)) return false;
  return true;
}

export function presetOf(entries: ListedEntry[], selected: Set<string>): Preset { // which preset the ticked boxes add up to, so the right one shows as picked
  if (sameSet(selected, selectionFor(entries, 'suggested'))) return 'suggested';
  if (selected.size === 0) return 'keep';
  if (sameSet(selected, selectionFor(entries, 'everything'))) return 'everything';
  return 'custom';
}

export interface Group {
  kind: FileKind;
  entries: ListedEntry[];
  size: number; // bytes for the whole group
  ticked: number;
}

export function groups(entries: ListedEntry[], selected: Set<string>): Group[] {
  const boxes = tickable(entries);
  return KIND_ORDER.map((kind) => {
    const inKind = boxes
      .filter((entry) => entry.kind === kind)
      .sort((a, b) => Number(b.directory) - Number(a.directory) || b.size - a.size || a.name.localeCompare(b.name)); // folders first, then by size, what matters most goes on top
    return {
      kind,
      entries: inKind,
      size: inKind.reduce((sum, entry) => sum + entry.size, 0),
      ticked: inKind.filter((entry) => selected.has(entry.name)).length,
    };
  }).filter((group) => group.entries.length > 0);
}

export interface Totals {
  count: number;
  bytes: number;
  worlds: string[]; // ticked worlds by name, removing one gets called out before the install starts
  everything: boolean; // everything tickable is ticked
}

export function totals(entries: ListedEntry[], selected: Set<string>): Totals {
  const boxes = tickable(entries);
  const ticked = boxes.filter((entry) => selected.has(entry.name));
  return {
    count: ticked.length,
    bytes: ticked.reduce((sum, entry) => sum + entry.size, 0),
    worlds: ticked.filter((entry) => entry.kind === 'world').map((entry) => entry.name),
    everything: boxes.length > 0 && ticked.length === boxes.length,
  };
}

export function removalList(entries: ListedEntry[], selected: Set<string>): string[] { // names to send: only ticked ones still in the list
  return tickable(entries)
    .filter((entry) => selected.has(entry.name))
    .map((entry) => entry.name);
}

export function toggled(selected: Set<string>, names: string[], on: boolean): Set<string> {
  const next = new Set(selected);
  for (const name of names) {
    if (on) next.add(name);
    else next.delete(name);
  }
  return next;
}
