import type { ImageOption, JavaChoice, Overview, ProviderId, Release } from './schemas.ts';
import { table } from './format.ts';

export function javaChoice(overview: Pick<Overview, 'images' | 'currentImage'>, needed: number): JavaChoice { // exact java match or the nearest newer one, java 8 era only takes exact since old mc hates newer java. same rule as best_image in the backend
  let image: ImageOption | null = overview.images.find((option) => option.java === needed) ?? null;
  if (!image && needed > 8) {
    image =
      overview.images
        .filter((option) => option.java !== null && option.java > needed)
        .sort((a, b) => (a.java ?? 0) - (b.java ?? 0))[0] ?? null;
  }
  return {
    needed,
    image,
    exact: image?.java === needed,
    current: image !== null && image.image === overview.currentImage,
  };
}

export function compact(count: number): string { // 23463675 -> "23.5M", for download counts where the exact number doesn't matter
  if (count < 1000) return String(count);
  const steps: [number, string][] = [
    [1e9, 'B'],
    [1e6, 'M'],
    [1e3, 'K'],
  ];
  for (const [value, unit] of steps) {
    if (count >= value) {
      const scaled = count / value;
      return `${scaled >= 100 ? Math.round(scaled) : scaled.toFixed(1).replace(/\.0$/, '')}${unit}`;
    }
  }
  return String(count);
}

const LOADERS = table<string>({
  forge: 'Forge',
  neoforge: 'NeoForge',
  fabric: 'Fabric',
  quilt: 'Quilt',
});

export function loaderLabel(id: string): string {
  return LOADERS[id] ?? id.charAt(0).toUpperCase() + id.slice(1);
}

export const PROVIDER_NAMES: Record<ProviderId, string> = {
  modrinth: 'Modrinth',
  curseforge: 'CurseForge',
  ftb: 'Feed The Beast',
  technic: 'Technic',
  voidswrath: 'Voids Wrath',
};

export function methodLabel(release: Release): string { // how a version gets onto the server, short for a list
  switch (release.method) {
    case 'server_pack':
      return 'Server pack';
    case 'client_pack':
      return 'Built from the launcher pack';
    case 'ftb':
      return "FTB's installer";
    default:
      return 'Not installable';
  }
}

export function versionRange(versions: string[]): string { // "1.20.1", "1.20.1 and 1.19.2", "1.21.1 and 4 more"
  if (versions.length === 0) return '';
  if (versions.length === 1) return versions[0];
  if (versions.length === 2) return `${versions[0]} and ${versions[1]}`;
  return `${versions[0]} and ${versions.length - 1} more`;
}

export function defaultRelease(releases: Release[]): Release | null { // first version a customer would want by default: an installable release, else anything installable
  const installable = releases.filter((release) => release.method !== 'unavailable');
  return installable.find((release) => release.channel === 'release') ?? installable[0] ?? null;
}

export function isPackArchive(name: string): boolean { // file names the installer can open as a pack
  return /\.(zip|mrpack|tar\.gz|tgz|tar)$/i.test(name);
}

export function memoryLabel(megabytes: number): string { // 8192 -> "8 GB", 6144 -> "6 GB", 3584 -> "3.5 GB"
  const gigabytes = megabytes / 1024;
  return gigabytes >= 1 ? `${Number(gigabytes.toFixed(1))} GB` : `${megabytes} MB`;
}
