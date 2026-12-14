import type { Identified, Installed, SoftwareType } from './schemas.ts';

export function size(bytes: number): string { // 1536 -> "1.5 KB". 1024 based like the file manager since people are deciding what to delete, short unit names
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const digits = unit === 0 || value >= 100 ? 0 : 1;
  return `${value.toFixed(digits)} ${units[unit]}`;
}

export function duration(seconds: number): string { // 604800 -> "7 days", for trash retention
  if (seconds >= 2 * 86400 || seconds % 86400 === 0) return plural(Math.round(seconds / 86400), 'day');
  if (seconds >= 2 * 3600 || seconds % 3600 === 0) return plural(Math.round(seconds / 3600), 'hour');
  return plural(Math.max(1, Math.round(seconds / 60)), 'minute');
}

export function plural(count: number, one: string, many = `${one}s`): string {
  return `${count.toLocaleString()} ${count === 1 ? one : many}`;
}

export function parseDate(text: string | null | undefined): Date | null { // mcjars dates have no timezone, they're utc
  if (!text) return null;
  const date = new Date(/[zZ]|[+-]\d\d:?\d\d$/.test(text) ? text : `${text}Z`);
  return Number.isNaN(date.getTime()) ? null : date;
}

export function shortDate(text: string | null | undefined): string {
  const date = parseDate(text);
  if (!date) return '';
  return date.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
}

export function ago(text: string | null | undefined, now = new Date()): string {
  const date = parseDate(text);
  if (!date) return '';
  const seconds = Math.max(0, (now.getTime() - date.getTime()) / 1000);
  if (seconds < 90) return 'just now';
  const steps: [number, string][] = [
    [60, 'minute'],
    [60, 'hour'],
    [24, 'day'],
    [30, 'month'],
    [12, 'year'],
  ];
  let value = seconds;
  let name = 'second';
  for (const [factor, unit] of steps) {
    if (value < factor) break;
    value /= factor;
    name = unit;
  }
  const whole = Math.floor(value);
  return `${whole} ${name}${whole === 1 ? '' : 's'} ago`;
}

export function compareVersions(a: string, b: string): number { // "1.21.4" vs "1.20.1" etc, positive when a is newer
  const split = (text: string) => text.split(/[.\-+_]/).map((part) => (/^\d+$/.test(part) ? Number(part) : part));
  const left = split(a);
  const right = split(b);
  for (let i = 0; i < Math.max(left.length, right.length); i += 1) {
    const x = left[i];
    const y = right[i];
    if (x === undefined) return typeof y === 'number' ? -1 : 1;
    if (y === undefined) return typeof x === 'number' ? 1 : -1;
    if (typeof x === 'number' && typeof y === 'number') {
      if (x !== y) return x - y;
    } else if (String(x) !== String(y)) {
      if (typeof x === 'number') return 1; // number beats text at the same spot: 1.21 > 1.21-pre1
      if (typeof y === 'number') return -1;
      return String(x) < String(y) ? -1 : 1;
    }
  }
  return 0;
}

export function table<T>(entries: Record<string, T>): Record<string, T> { // lookup table for outside names (server records, catalogues). no prototype so TABLE["constructor"] is undefined instead of a function
  return Object.assign(Object.create(null) as Record<string, T>, entries);
}

const LOADER_NAMES = table<string>({
  vanilla: 'Vanilla',
  paper: 'Paper',
  purpur: 'Purpur',
  pufferfish: 'Pufferfish',
  folia: 'Folia',
  spigot: 'Spigot',
  fabric: 'Fabric',
  legacy_fabric: 'Legacy Fabric',
  quilt: 'Quilt',
  forge: 'Forge',
  neoforge: 'NeoForge',
  velocity: 'Velocity',
  bungeecord: 'BungeeCord',
  waterfall: 'Waterfall',
  sponge: 'Sponge',
  mohist: 'Mohist',
  arclight: 'Arclight',
});

export function loaderName(id: string | null | undefined, types?: SoftwareType[]): string {
  if (!id) return 'Server software';
  const known = types?.find((type) => type.id.toLowerCase() === id.toLowerCase());
  if (known) return known.name;
  return LOADER_NAMES[id.toLowerCase()] ?? id.charAt(0).toUpperCase() + id.slice(1).toLowerCase();
}

export interface Current {
  loader: string | null; // mcjars id lowercased: paper, neoforge
  minecraft: string | null;
  loaderVersion: string | null;
  name: string; // "Paper", "NeoForge 21.1.268"
  source: 'installed' | 'detected'; // we installed it, or recognised the jar
  packName: string | null;
}

export function currentSoftware( // from our own record or the recognised jar
  installed: Installed | null,
  detected: Identified | null,
  types?: SoftwareType[],
): Current | null {
  if (installed && (installed.loader || installed.title)) {
    const base = loaderName(installed.loader, types);
    const showsVersion = installed.loaderVersion && installed.loader !== 'vanilla';
    return {
      loader: installed.loader?.toLowerCase() ?? null,
      minecraft: installed.minecraft,
      loaderVersion: installed.loaderVersion,
      name: showsVersion ? `${base} ${installed.loaderVersion}` : base,
      source: 'installed',
      packName: installed.kind === 'modpack' ? (installed.origin.name ?? installed.title) : null,
    };
  }
  if (detected) {
    const base = loaderName(detected.software, types);
    const version = detected.projectVersion ?? (detected.buildNumber > 0 && detected.software !== 'VANILLA' ? `build ${detected.buildNumber}` : null);
    return {
      loader: detected.software.toLowerCase(),
      minecraft: detected.minecraft,
      loaderVersion: detected.projectVersion,
      name: version ? `${base} ${version}` : base,
      source: 'detected',
      packName: null,
    };
  }
  return null;
}

export function siteOf(url: string | null | undefined): string { // site an outside link goes to (github.com), shown next to it so nobody has to guess where a stranger's button leads. empty if unreadable
  if (!url) return '';
  try {
    return new URL(url).hostname.replace(/^www\./, '');
  } catch {
    return '';
  }
}
