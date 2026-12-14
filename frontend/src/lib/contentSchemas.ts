import { z } from 'zod';
import { bodySchema } from './schemas.ts';

// mods/plugins api shapes (see content in the backend). camelCase here, parseFromApi maps snake_case onto them

export const kindSchema = z.enum(['mods', 'plugins']);
export const sourceIdSchema = z.enum(['modrinth', 'curseforge', 'hangar', 'spigot']);
export const sideSchema = z.enum(['client', 'server', 'both', 'unknown']);
export const channelSchema = z.enum(['release', 'beta', 'alpha']);

export const choiceSchema = z.object({ id: z.string(), name: z.string() });

export const platformSchema = z.object({
  software: z.string().nullable(),
  softwareName: z.string().nullable(),
  minecraft: z.string().nullable(),
  knownFrom: z.string().nullable(),
  mods: z.array(z.string()),
  plugins: z.array(z.string()),
  proxy: z.boolean(),
  pack: z.string().nullable(),
  serverPack: z.boolean(),
});

export const softwareChoiceSchema = z.object({
  id: z.string(),
  name: z.string(),
  mods: z.boolean(),
  plugins: z.boolean(),
  proxy: z.boolean(),
});

export const sourceInfoSchema = z.object({
  id: sourceIdSchema,
  name: z.string(),
  homepage: z.string(),
  unavailable: z.string(),
  sorts: z.array(choiceSchema),
  note: z.string().default(''),
});

export const missingSchema = z.object({ source: sourceIdSchema, project: z.string(), name: z.string() });

export const problemSchema = z.object({
  kind: z.string(),
  text: z.string(),
  missing: z.array(missingSchema).default([]),
});

export const offerSchema = z.object({
  versionId: z.string(),
  version: z.string(),
  channel: channelSchema,
});

export const contentFileSchema = z.object({
  file: z.string(),
  enabled: z.boolean(),
  size: z.number(),
  modified: z.string(),
  source: sourceIdSchema.nullable(),
  project: z.string().nullable(),
  name: z.string(),
  summary: z.string().nullable(),
  icon: z.string().nullable(),
  website: z.string().nullable(),
  version: z.string().nullable(),
  versionId: z.string().nullable(),
  channel: channelSchema.nullable(),
  side: sideSchema,
  problems: z.array(problemSchema),
  update: offerSchema.nullable(),
});

export const contentOverviewSchema = z.object({
  platform: platformSchema,
  software: z.array(softwareChoiceSchema),
  minecraft: z.array(z.string()).default([]),
  sources: z.array(sourceInfoSchema),
  files: z.array(contentFileSchema),
  truncated: z.boolean(),
  notes: z.array(z.string()),
  busy: z.boolean(),
  running: z.boolean().nullable(),
  trash: z.boolean(),
  trashRetention: z.number().nullable(),
  canInstall: z.boolean(),
  canToggle: z.boolean(),
  canRemove: z.boolean(),
  canChoose: z.boolean(),
  versionsEnabled: z.boolean(),
  modsEnabled: z.boolean(),
  pluginsEnabled: z.boolean(),
});

export const cardSchema = z.object({
  source: sourceIdSchema,
  id: z.string(),
  name: z.string(),
  summary: z.string(),
  icon: z.string().nullable(),
  author: z.string().nullable(),
  downloads: z.number().nullable(),
  updated: z.string().nullable(),
  categories: z.array(z.string()),
  side: sideSchema,
  website: z.string().nullable(),
  blocked: z // set when it can only be viewed here: paid plugin, file hosted elsewhere
    .object({ label: z.string(), why: z.string(), link: z.string().nullable() })
    .nullable()
    .default(null),
});

export const contentFoundSchema = z.object({
  items: z.array(cardSchema),
  page: z.number(),
  pages: z.number(),
  total: z.number().nullable(),
});

export const projectSchema = cardSchema.extend({
  body: bodySchema,
  links: z.array(z.object({ name: z.string(), url: z.string() })),
  license: z.string().nullable(),
  loaders: z.array(z.string()),
  minecraft: z.array(z.string()),
});

export const contentVersionSchema = z.object({
  id: z.string(),
  name: z.string(),
  channel: channelSchema,
  minecraft: z.array(z.string()),
  loaders: z.array(z.string()),
  published: z.string().nullable(),
  downloads: z.number().nullable(),
  size: z.number().nullable(),
  file: z.string(),
  fits: z.boolean(),
  unavailable: z.string(),
  manual: z.string().nullable(),
  side: sideSchema,
});

export const contentVersionsSchema = z.object({
  versions: z.array(contentVersionSchema),
  page: z.number(),
  pages: z.number(),
});

export const categoriesSchema = z.object({ categories: z.array(choiceSchema) });

export const planStepSchema = z.object({
  source: sourceIdSchema,
  project: z.string(),
  name: z.string(),
  icon: z.string().nullable(),
  website: z.string().nullable(),
  main: z.boolean(),
  versionId: z.string(),
  version: z.string(),
  channel: channelSchema,
  file: z.string(),
  size: z.number().nullable(),
  action: z.enum(['install', 'replace', 'keep', 'unavailable']),
  existing: z.string().nullable(),
  existingVersion: z.string().nullable(),
  unavailable: z.string(),
  manual: z.string().nullable(),
  warnings: z.array(z.object({ kind: z.string(), text: z.string() })),
});

export const planSchema = z.object({
  steps: z.array(planStepSchema),
  needsElsewhere: z.array(z.string()),
  clashes: z.array(z.string()),
});

export const installedFileSchema = z.object({
  file: z.string(),
  enabled: z.boolean(),
  replaced: z.array(z.string()),
  replacedToTrash: z.boolean(),
  unchanged: z.boolean(),
});

export const toggledSchema = z.object({ file: z.string(), enabled: z.boolean() });
export const removedSchema = z.object({ removed: z.array(z.string()), toTrash: z.boolean() });
export const platformResponseSchema = z.object({ platform: platformSchema });

export type Kind = z.infer<typeof kindSchema>;
export type SourceId = z.infer<typeof sourceIdSchema>;
export type Side = z.infer<typeof sideSchema>;
export type Channel = z.infer<typeof channelSchema>;
export type Choice = z.infer<typeof choiceSchema>;
export type Platform = z.infer<typeof platformSchema>;
export type SoftwareChoice = z.infer<typeof softwareChoiceSchema>;
export type SourceInfo = z.infer<typeof sourceInfoSchema>;
export type Missing = z.infer<typeof missingSchema>;
export type Problem = z.infer<typeof problemSchema>;
export type ContentFile = z.infer<typeof contentFileSchema>;
export type ContentOverview = z.infer<typeof contentOverviewSchema>;
export type Card = z.infer<typeof cardSchema>;
export type ContentFound = z.infer<typeof contentFoundSchema>;
export type Project = z.infer<typeof projectSchema>;
export type ContentVersion = z.infer<typeof contentVersionSchema>;
export type ContentVersions = z.infer<typeof contentVersionsSchema>;
export type PlanStep = z.infer<typeof planStepSchema>;
export type Plan = z.infer<typeof planSchema>;
export type InstalledFile = z.infer<typeof installedFileSchema>;
export type Removed = z.infer<typeof removedSchema>;
