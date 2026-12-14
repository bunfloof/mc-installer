import { useParams } from 'react-router';
import { useServerStore } from '@/stores/server.ts';
import type { Installed, ProviderId } from '../../lib/schemas.ts';

export function useModpacksPath(): string { // works from any of its sub pages
  const params = useParams();
  const server = useServerStore((state) => state.server);
  return `/server/${params.id ?? server.uuidShort}/modpacks`;
}

export function packPath(base: string, provider: ProviderId, pack: string): string {
  return `${base}/${provider}/${encodeURIComponent(pack)}`;
}

export function isInstalledPack(installed: Installed | null, provider: string, pack: string): boolean { // whether the server's record says this exact pack is installed
  return installed?.kind === 'modpack' && installed.origin.provider === provider && installed.origin.project === pack;
}
