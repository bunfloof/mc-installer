import type { Card, ContentFile, Kind, Platform, SourceId } from './contentSchemas.ts';
import { duration, loaderName, table } from './format.ts';

export const WORDS: Record<Kind, { title: string; one: string; many: string; folder: string }> = { // what each page calls the stuff it holds
  mods: { title: 'Mods', one: 'mod', many: 'mods', folder: 'mods' },
  plugins: { title: 'Plugins', one: 'plugin', many: 'plugins', folder: 'plugins' },
};

export const SOURCE_NAMES: Record<SourceId, string> = {
  modrinth: 'Modrinth',
  curseforge: 'CurseForge',
  hangar: 'Hangar',
  spigot: 'SpigotMC',
};

export const CHANNEL_NAMES = table<string>({ beta: 'Beta', alpha: 'Alpha' });

export function loads(platform: Platform, kind: Kind): boolean | null { // null = unknown
  if (!platform.software) return null;
  return (kind === 'mods' ? platform.mods : platform.plugins).length > 0;
}

export function platformName(platform: Platform): string { // "Paper 1.21.4", "Velocity", "Forge"
  const name = platform.softwareName ?? 'Unknown software';
  return platform.minecraft && !platform.proxy ? `${name} ${platform.minecraft}` : name;
}

export function listed(names: string[]): string { // "Paper", "Paper and Spigot", "Paper, Spigot and Bukkit"
  if (names.length <= 1) return names[0] ?? '';
  return `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
}

export function loaderNames(ids: string[]): string {
  return listed(ids.map((id) => loaderName(id)));
}

function key(name: string): string { // letters and digits only, for comparing names across catalogues
  return name.toLowerCase().replace(/[^a-z0-9]/g, '');
}

export function installedFile(files: ContentFile[], card: Pick<Card, 'source' | 'id' | 'name'>): ContentFile | undefined { // file in the folder that is this entry, if it's on the server: same project + catalogue, or the same name for stuff from another catalogue
  const id = card.id.toLowerCase();
  const name = key(card.name);
  return (
    files.find((file) => file.source === card.source && file.project?.toLowerCase() === id) ??
    (name.length >= 3
      ? files.find((file) => file.source !== null && file.source !== card.source && key(file.name) === name)
      : undefined)
  );
}

export function trashSentence(overview: { trash: boolean; trashRetention: number | null }, many: boolean): string { // what happens to a removed/replaced file, as a sentence
  if (!overview.trash) {
    return many ? 'They are deleted for good: this server has no trash.' : 'It is deleted for good: this server has no trash.';
  }
  const where = many ? "They go to the server's trash" : "It goes to the server's trash";
  return overview.trashRetention
    ? `${where}, where ${many ? 'they stay' : 'it stays'} for ${duration(overview.trashRetention)}.`
    : `${where}.`;
}
