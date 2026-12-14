import { axiosInstance } from '@/api/axios.ts';
import { parseFromApi } from '@/lib/serialization/api-transform.ts';
import {
  type BuildsResponse,
  bodySchema,
  buildsResponseSchema,
  type Found,
  foundSchema,
  type PackBody,
  type PackPage,
  packPageSchema,
  type ProviderId,
  type ProvidersResponse,
  providersResponseSchema,
  type Releases,
  releasesSchema,
  type FilesResponse,
  filesResponseSchema,
  type Overview,
  overviewSchema,
  type SoftwareType,
  type Started,
  startedSchema,
  typesResponseSchema,
  versionsResponseSchema,
} from '../lib/schemas.ts';

const base = (serverUuid: string) => `/api/client/servers/${serverUuid}/minecraft`;

export async function getOverview(serverUuid: string): Promise<Overview> {
  const { data } = await axiosInstance.get(base(serverUuid));
  return parseFromApi(overviewSchema, data);
}

export async function getSoftwareTypes(serverUuid: string): Promise<SoftwareType[]> {
  const { data } = await axiosInstance.get(`${base(serverUuid)}/software`);
  return parseFromApi(typesResponseSchema, data).types;
}

export async function getSoftwareVersions(serverUuid: string, software: string) {
  const { data } = await axiosInstance.get(`${base(serverUuid)}/software/${encodeURIComponent(software)}`);
  return parseFromApi(versionsResponseSchema, data);
}

export async function getBuilds(serverUuid: string, software: string, version: string): Promise<BuildsResponse> {
  const { data } = await axiosInstance.get(
    `${base(serverUuid)}/software/${encodeURIComponent(software)}/${encodeURIComponent(version)}`,
  );
  return parseFromApi(buildsResponseSchema, data);
}

export async function getFiles(serverUuid: string, purpose: 'software' | 'modpack'): Promise<FilesResponse> {
  const { data } = await axiosInstance.get(`${base(serverUuid)}/files`, { params: { purpose } });
  return parseFromApi(filesResponseSchema, data);
}

export interface InstallSoftware {
  software: string;
  version: string;
  build: number;
  remove: string[]; // exactly the names the customer saw ticked, nothing else gets removed
  acceptEula: boolean;
  startOnCompletion: boolean;
  dockerImage: string | null;
}

export async function installSoftware(serverUuid: string, install: InstallSoftware): Promise<Started> {
  const { data } = await axiosInstance.post(`${base(serverUuid)}/software/install`, {
    software: install.software,
    version: install.version,
    build: install.build,
    remove: install.remove,
    accept_eula: install.acceptEula,
    start_on_completion: install.startOnCompletion,
    docker_image: install.dockerImage,
  });
  return parseFromApi(startedSchema, data);
}

// modpacks

export interface PackSearch {
  query: string;
  page: number;
  minecraft: string | null;
  loader: string | null;
  sort: string | null;
  clientPacks: boolean;
}

const pack = (serverUuid: string, provider: ProviderId, id?: string) =>
  `${base(serverUuid)}/packs/${provider}${id === undefined ? '' : `/${encodeURIComponent(id)}`}`;

export async function getProviders(serverUuid: string): Promise<ProvidersResponse> {
  const { data } = await axiosInstance.get(`${base(serverUuid)}/packs`);
  return parseFromApi(providersResponseSchema, data);
}

export async function searchPacks(serverUuid: string, provider: ProviderId, search: PackSearch): Promise<Found> {
  const { data } = await axiosInstance.get(pack(serverUuid, provider), {
    params: {
      query: search.query || undefined,
      page: search.page > 1 ? search.page : undefined,
      minecraft: search.minecraft ?? undefined,
      loader: search.loader ?? undefined,
      sort: search.sort ?? undefined,
      client_packs: search.clientPacks ? true : undefined,
    },
  });
  return parseFromApi(foundSchema, data);
}

export async function getPack(serverUuid: string, provider: ProviderId, id: string): Promise<PackPage> {
  const { data } = await axiosInstance.get(pack(serverUuid, provider, id));
  return parseFromApi(packPageSchema, data);
}

export async function getReleases(serverUuid: string, provider: ProviderId, id: string, page: number): Promise<Releases> {
  const { data } = await axiosInstance.get(`${pack(serverUuid, provider, id)}/versions`, { params: { page } });
  return parseFromApi(releasesSchema, data);
}

export async function getChangelog(
  serverUuid: string,
  provider: ProviderId,
  id: string,
  release: string,
): Promise<PackBody> {
  const { data } = await axiosInstance.get(
    `${pack(serverUuid, provider, id)}/versions/${encodeURIComponent(release)}/changelog`,
  );
  return parseFromApi(bodySchema, data);
}

export type PackSource = // only names, the panel works out the rest
  | { from: 'catalogue'; provider: ProviderId; pack: string; version: string; fromClientPack: boolean }
  | { from: 'file'; path: string; removeFile: boolean }
  | { from: 'link'; url: string }
  | { from: 'profile'; code: string };

export interface InstallPack {
  source: PackSource;
  remove: string[];
  acceptEula: boolean;
  startOnCompletion: boolean;
  dockerImage: string | null;
  matchImage: boolean;
}

export async function installPack(serverUuid: string, install: InstallPack): Promise<Started> {
  const source = install.source;
  const { data } = await axiosInstance.post(`${base(serverUuid)}/packs/install`, {
    from: source.from,
    ...(source.from === 'catalogue'
      ? {
          provider: source.provider,
          pack: source.pack,
          version: source.version,
          from_client_pack: source.fromClientPack,
        }
      : source.from === 'file'
        ? { path: source.path, remove_file: source.removeFile }
        : source.from === 'link'
          ? { url: source.url }
          : { code: source.code }),
    remove: install.remove,
    accept_eula: install.acceptEula,
    start_on_completion: install.startOnCompletion,
    docker_image: install.dockerImage,
    match_image: install.matchImage,
  });
  return parseFromApi(startedSchema, data);
}

export const queryKeys = {
  providers: (serverUuid: string) => ['minecraft-installer', 'providers', serverUuid] as const,
  packs: (provider: string, search: PackSearch) => ['minecraft-installer', 'packs', provider, search] as const,
  pack: (provider: string, id: string) => ['minecraft-installer', 'pack', provider, id] as const,
  releases: (provider: string, id: string) => ['minecraft-installer', 'releases', provider, id] as const,
  changelog: (provider: string, id: string, release: string) =>
    ['minecraft-installer', 'changelog', provider, id, release] as const,
  overview: (serverUuid: string) => ['minecraft-installer', 'overview', serverUuid] as const,
  types: () => ['minecraft-installer', 'types'] as const,
  versions: (software: string) => ['minecraft-installer', 'versions', software] as const,
  builds: (serverUuid: string, software: string, version: string) =>
    ['minecraft-installer', 'builds', serverUuid, software, version] as const,
  files: (serverUuid: string, purpose: string) => ['minecraft-installer', 'files', serverUuid, purpose] as const,
};
