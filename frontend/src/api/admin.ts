import { axiosInstance } from '@/api/axios.ts';
import { parseFromApi } from '@/lib/serialization/api-transform.ts';
import {
  keyCheckSchema,
  type Settings,
  type SettingsResponse,
  settingsResponseSchema,
  settingsSchema,
} from '../lib/schemas.ts';

const URL = '/api/admin/extensions/com.foxomy.minecraft/settings';

export async function getSettings(): Promise<SettingsResponse> {
  const { data } = await axiosInstance.get(URL);
  return parseFromApi(settingsResponseSchema, data);
}

export interface SettingsUpdate {
  versionsEnabled: boolean;
  modpacksEnabled: boolean;
  modsEnabled: boolean;
  pluginsEnabled: boolean;
  spigotEnabled: boolean;
  eggs: string[];
  mcjarsUrl: string;
  installerImage: string;
  userAgent: string;
  curseforgeKey?: string; // undefined keeps the stored key, '' removes it, anything else replaces it
  hiddenTypes: string[];
  allowPermanentDelete: boolean;
  hiddenProviders: string[];
  ownPacksEnabled: boolean;
  panelUrl: string;
  modCheck: 'normal' | 'careful' | 'off';
  modsAlwaysKept: string[];
  modsAlwaysRemoved: string[];
}

export async function updateSettings(values: SettingsUpdate): Promise<Settings> {
  const { data } = await axiosInstance.put(URL, {
    versions_enabled: values.versionsEnabled,
    modpacks_enabled: values.modpacksEnabled,
    mods_enabled: values.modsEnabled,
    plugins_enabled: values.pluginsEnabled,
    spigot_enabled: values.spigotEnabled,
    eggs: values.eggs,
    mcjars_url: values.mcjarsUrl,
    installer_image: values.installerImage,
    user_agent: values.userAgent,
    ...(values.curseforgeKey === undefined ? {} : { curseforge_key: values.curseforgeKey }),
    hidden_types: values.hiddenTypes,
    allow_permanent_delete: values.allowPermanentDelete,
    hidden_providers: values.hiddenProviders,
    own_packs_enabled: values.ownPacksEnabled,
    panel_url: values.panelUrl.trim(),
    mod_check: values.modCheck,
    mods_always_kept: values.modsAlwaysKept,
    mods_always_removed: values.modsAlwaysRemoved,
  });
  return parseFromApi(settingsSchema, data.settings);
}

export async function checkCurseforgeKey(): Promise<{ works: boolean; problem: string | null }> { // the key itself never comes back
  const { data } = await axiosInstance.post('/api/admin/extensions/com.foxomy.minecraft/curseforge-key-check');
  return parseFromApi(keyCheckSchema, data);
}
