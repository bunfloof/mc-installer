import { z } from 'zod';

// what our api sends. keys are camelCase here, the panel's parseFromApi maps snake_case onto them and checks the shape

export const startPlanSchema = z.object({
  jar: z.string().nullable(),
  jarVariable: z.string().nullable(),
  argsFile: z.enum(['never', 'if_present', 'always']),
  serverjarFile: z.boolean(),
});

export const startProblemSchema = z.object({
  problem: z.enum(['not_java', 'jar_name', 'unrecognised', 'not_offered']),
  variable: z.string().nullable().optional(),
  value: z.string().optional(),
});

export const originSchema = z.object({
  provider: z.string().nullable(),
  software: z.string().nullable(),
  version: z.string().nullable(),
  build: z.number().nullable(),
  project: z.string().nullable(),
  release: z.string().nullable(),
  name: z.string().nullable(),
  releaseName: z.string().nullable(),
  icon: z.string().nullable(),
  startBefore: z.string().nullable().optional(),
});

export const installedSchema = z.object({
  kind: z.string().nullable(),
  mods: z.number().nullable().optional(),
  modsChecked: z.boolean().nullable().optional(),
  title: z.string().nullable(),
  minecraft: z.string().nullable(),
  loader: z.string().nullable(),
  loaderVersion: z.string().nullable(),
  java: z.number().nullable(),
  start: z.string().nullable(),
  installedAt: z.string().nullable(),
  origin: originSchema,
});

export const identifiedSchema = z.object({
  software: z.string(),
  minecraft: z.string().nullable(),
  projectVersion: z.string().nullable(),
  name: z.string(),
  buildNumber: z.number(),
});

export const outcomeSchema = z.object({
  plan: z.string(),
  title: z.string(),
  successful: z.boolean(),
  restored: z.number(),
  inTrash: z.number(),
  at: z.string(),
});

export const reportSchema = z.object({
  plan: z.string().nullable(),
  title: z.string().nullable(),
  ok: z.boolean().nullable(),
  failure: z.string().nullish(),
  phase: z.string().nullable(),
  at: z.string().nullable(),
  warnings: z.array(z.string()),
  notes: z.array(z.string()),
  clientMods: z
    .array(z.object({ file: z.string(), name: z.string(), action: z.string(), why: z.string() }))
    .default([]),
  missing: z
    .array(
      z.object({
        name: z.string(),
        folder: z.string().nullable(),
        why: z.string(),
        page: z.string().nullable(),
        required: z.boolean().nullable(),
      }),
    )
    .default([]),
});

export const imageOptionSchema = z.object({
  name: z.string(),
  image: z.string(),
  java: z.number().nullable(),
});

export const startResetSchema = z.object({ // start cmd is one an install can't serve, so an install resets it
  current: z.string(),
  name: z.string(),
  command: z.string(),
  allowed: z.boolean(),
});

export const overviewSchema = z.object({
  versionsEnabled: z.boolean(),
  modpacksEnabled: z.boolean(),
  modsEnabled: z.boolean().default(true),
  pluginsEnabled: z.boolean().default(true),
  ownPacksEnabled: z.boolean().default(true),
  busy: z.boolean(),
  start: startPlanSchema.nullable(),
  startProblem: startProblemSchema.nullable(),
  startReset: startResetSchema.nullable().default(null),
  installed: installedSchema.nullable(),
  detected: identifiedSchema.nullable(),
  lookupFailed: z.boolean(),
  outcome: outcomeSchema.nullable(),
  report: reportSchema.nullable(),
  images: z.array(imageOptionSchema),
  currentImage: z.string(),
  canChangeImage: z.boolean(),
  trash: z.boolean(),
  trashRetention: z.number().nullable(),
  permanentDeleteAllowed: z.boolean(),
  canInstall: z.boolean(),
  canRemove: z.boolean(),
  canStart: z.boolean(),
  canListFiles: z.boolean(),
});

export const softwareTypeSchema = z.object({
  id: z.string(),
  name: z.string(),
  group: z.string(),
  icon: z.string(),
  color: z.string(),
  homepage: z.string(),
  description: z.string(),
  deprecated: z.boolean(),
  experimental: z.boolean(),
  categories: z.array(z.string()),
  compatibility: z.array(z.string()),
  builds: z.number(),
  byMinecraftVersion: z.boolean(),
});

export const softwareVersionSchema = z.object({
  id: z.string(),
  kind: z.string(),
  supported: z.boolean(),
  java: z.number().nullable(),
  builds: z.number(),
  created: z.string().nullable(),
});

export const buildSchema = z.object({
  id: z.number(),
  name: z.string(),
  buildNumber: z.number(),
  minecraft: z.string().nullable(),
  projectVersion: z.string().nullable(),
  experimental: z.boolean(),
  size: z.number(),
  changes: z.array(z.string()),
  created: z.string().nullable(),
  title: z.string(),
});

export const javaChoiceSchema = z.object({
  needed: z.number(),
  image: imageOptionSchema.nullable(),
  exact: z.boolean(),
  current: z.boolean(),
});

export const fileKindSchema = z.enum(['software', 'mods', 'world', 'settings', 'logs', 'other']);

export const listedEntrySchema = z.object({
  name: z.string(),
  directory: z.boolean(),
  size: z.number(),
  modified: z.string(),
  kind: fileKindSchema,
  suggested: z.boolean(),
  replaced: z.boolean(),
});

export const typesResponseSchema = z.object({ types: z.array(softwareTypeSchema) });
export const versionsResponseSchema = z.object({
  software: softwareTypeSchema,
  versions: z.array(softwareVersionSchema),
});
export const buildsResponseSchema = z.object({
  builds: z.array(buildSchema),
  java: javaChoiceSchema,
});
export const filesResponseSchema = z.object({
  entries: z.array(listedEntrySchema),
  truncated: z.boolean(),
  trash: z.boolean(),
  trashRetention: z.number().nullable(),
});
export const startedSchema = z.object({
  plan: z.string(),
  trashed: z.number(),
  permanent: z.boolean(),
});

export const settingsSchema = z.object({
  versionsEnabled: z.boolean(),
  modpacksEnabled: z.boolean(),
  modsEnabled: z.boolean().default(true),
  pluginsEnabled: z.boolean().default(true),
  spigotEnabled: z.boolean().default(true),
  eggs: z.array(z.string()).default([]),
  mcjarsUrl: z.string(),
  installerImage: z.string(),
  userAgent: z.string(),
  defaultUserAgent: z.string(),
  curseforgeKeySet: z.boolean(),
  hiddenTypes: z.array(z.string()),
  allowPermanentDelete: z.boolean(),
  hiddenProviders: z.array(z.string()),
  ownPacksEnabled: z.boolean(),
  panelUrl: z.string(),
  defaultPanelUrl: z.string(),
  modCheck: z.enum(['normal', 'careful', 'off']),
  modsAlwaysKept: z.array(z.string()),
  modsAlwaysRemoved: z.array(z.string()),
});
export const settingsResponseSchema = z.object({
  settings: settingsSchema,
  eggs: z.array(z.object({ uuid: z.string(), name: z.string(), nest: z.string(), java: z.boolean() })).default([]),
  types: z.array(z.object({ id: z.string(), name: z.string(), group: z.string() })),
  providers: z.array(z.object({ id: z.string(), name: z.string() })).default([]),
});
export const keyCheckSchema = z.object({ works: z.boolean(), problem: z.string().nullable() });

// modpacks

export const providerIdSchema = z.enum(['modrinth', 'curseforge', 'ftb', 'technic', 'voidswrath']);

export const providerInfoSchema = z.object({
  id: providerIdSchema,
  name: z.string(),
  homepage: z.string(),
  unavailable: z.string(),
  sorts: z.array(z.object({ id: z.string(), name: z.string() })),
  filterMinecraft: z.boolean(),
  filterLoader: z.boolean(),
  hasClientPacks: z.boolean(),
  searchNeedsWords: z.boolean(),
});

export const packCardSchema = z.object({
  provider: providerIdSchema,
  id: z.string(),
  name: z.string(),
  summary: z.string(),
  icon: z.string().nullable(),
  banner: z.string().nullable(),
  author: z.string().nullable(),
  downloads: z.number().nullable(),
  updated: z.string().nullable(),
  minecraft: z.array(z.string()),
  loaders: z.array(z.string()),
  tags: z.array(z.string()),
});

export const bodySchema = z.object({
  format: z.string(),
  content: z.string(),
});

export const memorySchema = z.object({ minimum: z.number(), recommended: z.number() });

export const packPageSchema = z.object({
  pack: packCardSchema,
  body: bodySchema,
  gallery: z.array(z.object({ url: z.string(), thumbnail: z.string().nullable(), title: z.string().nullable() })),
  links: z.array(z.object({ name: z.string(), url: z.string() })),
  website: z.string().nullable(),
  license: z.string().nullable(),
  followers: z.number().nullable(),
  memory: memorySchema.nullable(),
});

export const releaseSchema = z.object({
  id: z.string(),
  name: z.string(),
  channel: z.enum(['release', 'beta', 'alpha']),
  minecraft: z.array(z.string()),
  loaders: z.array(z.string()),
  loaderVersion: z.string().nullable(),
  published: z.string().nullable(),
  size: z.number().nullable(),
  downloads: z.number().nullable(),
  method: z.enum(['server_pack', 'client_pack', 'ftb', 'unavailable']),
  clientPackPossible: z.boolean(),
  java: z.number(),
  hasChangelog: z.boolean(),
  memory: memorySchema.nullable(),
  note: z.string().nullable(),
});

export const providersResponseSchema = z.object({
  providers: z.array(providerInfoSchema),
  ownPacks: z.boolean(),
  profileCodes: z.boolean(),
  minecraft: z.array(z.string()).default([]),
});
export const foundSchema = z.object({
  packs: z.array(packCardSchema),
  page: z.number(),
  pages: z.number(),
  total: z.number().nullable(),
});
export const releasesSchema = z.object({
  releases: z.array(releaseSchema),
  page: z.number(),
  pages: z.number(),
});

export type StartPlan = z.infer<typeof startPlanSchema>;
export type StartProblem = z.infer<typeof startProblemSchema>;
export type Installed = z.infer<typeof installedSchema>;
export type Identified = z.infer<typeof identifiedSchema>;
export type Outcome = z.infer<typeof outcomeSchema>;
export type Report = z.infer<typeof reportSchema>;
export type ImageOption = z.infer<typeof imageOptionSchema>;
export type Overview = z.infer<typeof overviewSchema>;
export type SoftwareType = z.infer<typeof softwareTypeSchema>;
export type SoftwareVersion = z.infer<typeof softwareVersionSchema>;
export type Build = z.infer<typeof buildSchema>;
export type JavaChoice = z.infer<typeof javaChoiceSchema>;
export type FileKind = z.infer<typeof fileKindSchema>;
export type ListedEntry = z.infer<typeof listedEntrySchema>;
export type BuildsResponse = z.infer<typeof buildsResponseSchema>;
export type FilesResponse = z.infer<typeof filesResponseSchema>;
export type Started = z.infer<typeof startedSchema>;
export type Settings = z.infer<typeof settingsSchema>;
export type ProviderId = z.infer<typeof providerIdSchema>;
export type ProviderInfo = z.infer<typeof providerInfoSchema>;
export type PackCard = z.infer<typeof packCardSchema>;
export type PackBody = z.infer<typeof bodySchema>;
export type PackPage = z.infer<typeof packPageSchema>;
export type Release = z.infer<typeof releaseSchema>;
export type ProvidersResponse = z.infer<typeof providersResponseSchema>;
export type Found = z.infer<typeof foundSchema>;
export type Releases = z.infer<typeof releasesSchema>;
export type SettingsResponse = z.infer<typeof settingsResponseSchema>;
