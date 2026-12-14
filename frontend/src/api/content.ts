import { axiosInstance } from '@/api/axios.ts';
import { parseFromApi } from '@/lib/serialization/api-transform.ts';
import {
  categoriesSchema,
  type Choice,
  type ContentFound,
  contentFoundSchema,
  type ContentOverview,
  contentOverviewSchema,
  type ContentVersions,
  contentVersionsSchema,
  type InstalledFile,
  installedFileSchema,
  type Kind,
  type Plan,
  planSchema,
  type Platform,
  platformResponseSchema,
  type Project,
  projectSchema,
  type Removed,
  removedSchema,
  type SourceId,
  toggledSchema,
} from '../lib/contentSchemas.ts';

// mods/plugins pages. the browser only ever names a catalogue, project and version, the panel figures out where the file comes from

const base = (serverUuid: string, kind: Kind) => `/api/client/servers/${serverUuid}/minecraft/content/${kind}`;
const project = (serverUuid: string, kind: Kind, source: SourceId, id: string) =>
  `${base(serverUuid, kind)}/project/${source}/${encodeURIComponent(id)}`;

export async function getContent(serverUuid: string, kind: Kind): Promise<ContentOverview> {
  const { data } = await axiosInstance.get(base(serverUuid, kind));
  return parseFromApi(contentOverviewSchema, data);
}

export interface ContentSearch {
  source: SourceId;
  query: string;
  page: number;
  sort: string | null;
  category: string | null;
  everything: boolean; // include stuff not made for what the server runs
  client: boolean | null; // include client only mods. null = panel decides
}

export async function searchContent(serverUuid: string, kind: Kind, search: ContentSearch): Promise<ContentFound> {
  const { data } = await axiosInstance.get(`${base(serverUuid, kind)}/search`, {
    params: {
      source: search.source,
      query: search.query || undefined,
      page: search.page > 1 ? search.page : undefined,
      sort: search.sort ?? undefined,
      category: search.category ?? undefined,
      everything: search.everything ? true : undefined,
      client: search.client ?? undefined,
    },
  });
  return parseFromApi(contentFoundSchema, data);
}

export async function getCategories(serverUuid: string, kind: Kind, source: SourceId): Promise<Choice[]> {
  const { data } = await axiosInstance.get(`${base(serverUuid, kind)}/categories`, { params: { source } });
  return parseFromApi(categoriesSchema, data).categories;
}

export async function getProject(serverUuid: string, kind: Kind, source: SourceId, id: string): Promise<Project> {
  const { data } = await axiosInstance.get(project(serverUuid, kind, source, id));
  return parseFromApi(projectSchema, data);
}

export async function getProjectVersions(
  serverUuid: string,
  kind: Kind,
  source: SourceId,
  id: string,
  page: number,
  everything: boolean,
): Promise<ContentVersions> {
  const { data } = await axiosInstance.get(`${project(serverUuid, kind, source, id)}/versions`, {
    params: { page, everything: everything ? true : undefined },
  });
  return parseFromApi(contentVersionsSchema, data);
}

export interface Wanted {
  source: SourceId;
  project: string;
  version: string | null; // null = newest version for what the server runs
}

export async function planInstall(serverUuid: string, kind: Kind, wanted: Wanted): Promise<Plan> {
  const { data } = await axiosInstance.post(`${base(serverUuid, kind)}/plan`, {
    source: wanted.source,
    project: wanted.project,
    version: wanted.version ?? undefined,
  });
  return parseFromApi(planSchema, data);
}

export async function installContent(
  serverUuid: string,
  kind: Kind,
  wanted: Wanted,
  replace: string | null, // file in the folder this replaces
): Promise<InstalledFile> {
  const { data } = await axiosInstance.post(
    `${base(serverUuid, kind)}/install`,
    {
      source: wanted.source,
      project: wanted.project,
      version: wanted.version ?? undefined,
      replace: replace ?? undefined,
    },
    { timeout: 180_000 }, // wings downloads the file while we wait
  );
  return parseFromApi(installedFileSchema, data);
}

export async function toggleContent(serverUuid: string, kind: Kind, file: string, enabled: boolean) {
  const { data } = await axiosInstance.post(`${base(serverUuid, kind)}/toggle`, { file, enabled });
  return parseFromApi(toggledSchema, data);
}

export async function removeContent(serverUuid: string, kind: Kind, files: string[]): Promise<Removed> {
  const { data } = await axiosInstance.post(`${base(serverUuid, kind)}/remove`, { files });
  return parseFromApi(removedSchema, data);
}

export async function choosePlatform( // software null = forget the choice and detect it again
  serverUuid: string,
  software: string | null,
  minecraft: string | null,
): Promise<Platform> {
  const { data } = await axiosInstance.put(`/api/client/servers/${serverUuid}/minecraft/content/platform`, {
    software: software ?? undefined,
    minecraft: minecraft ?? undefined,
  });
  return parseFromApi(platformResponseSchema, data).platform;
}

export const contentKeys = {
  all: (serverUuid: string) => ['minecraft-installer', 'content', serverUuid] as const,
  overview: (serverUuid: string, kind: Kind) => ['minecraft-installer', 'content', serverUuid, kind, 'overview'] as const,
  search: (serverUuid: string, kind: Kind, platform: string, search: ContentSearch) =>
    ['minecraft-installer', 'content', serverUuid, kind, 'search', platform, search] as const,
  categories: (kind: Kind, source: SourceId) => ['minecraft-installer', 'content-categories', kind, source] as const,
  project: (kind: Kind, source: SourceId, id: string) => ['minecraft-installer', 'content-project', kind, source, id] as const,
  versions: (serverUuid: string, kind: Kind, platform: string, source: SourceId, id: string, page: number, everything: boolean) =>
    ['minecraft-installer', 'content', serverUuid, kind, 'versions', platform, source, id, page, everything] as const,
  plan: (serverUuid: string, kind: Kind, wanted: Wanted) =>
    ['minecraft-installer', 'content', serverUuid, kind, 'plan', wanted] as const,
};
