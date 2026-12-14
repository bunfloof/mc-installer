import { Group, Stack } from '@mantine/core';
import { useForm } from '@mantine/form';
import { useEffect, useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import TitleCard from '@/elements/data-display/TitleCard.tsx';
import MultiSelect from '@/elements/input/MultiSelect.tsx';
import PasswordInput from '@/elements/input/PasswordInput.tsx';
import Select from '@/elements/input/Select.tsx';
import Switch from '@/elements/input/Switch.tsx';
import TagsInput from '@/elements/input/TagsInput.tsx';
import TextInput from '@/elements/input/TextInput.tsx';
import Text from '@/elements/typography/Text.tsx';
import { useToast } from '@/providers/ToastProvider.tsx';
import { checkCurseforgeKey, getSettings, updateSettings } from '../../api/admin.ts';
import type { Settings } from '../../lib/schemas.ts';

interface Values {
  versionsEnabled: boolean;
  modpacksEnabled: boolean;
  modsEnabled: boolean;
  pluginsEnabled: boolean;
  spigotEnabled: boolean;
  eggs: string[];
  mcjarsUrl: string;
  installerImage: string;
  userAgent: string;
  curseforgeKey: string;
  hiddenTypes: string[];
  allowPermanentDelete: boolean;
  hiddenProviders: string[];
  ownPacksEnabled: boolean;
  panelUrl: string;
  modCheck: 'normal' | 'careful' | 'off';
  modsAlwaysKept: string[];
  modsAlwaysRemoved: string[];
}

const MOD_PATTERN = /^[A-Za-z0-9._\-*+ ]{1,100}$/; // mod id, project name, or a file name with *

function valuesOf(settings: Settings): Values {
  return {
    versionsEnabled: settings.versionsEnabled,
    modpacksEnabled: settings.modpacksEnabled,
    modsEnabled: settings.modsEnabled,
    pluginsEnabled: settings.pluginsEnabled,
    spigotEnabled: settings.spigotEnabled,
    eggs: settings.eggs,
    mcjarsUrl: settings.mcjarsUrl,
    installerImage: settings.installerImage,
    userAgent: settings.userAgent,
    curseforgeKey: '',
    hiddenTypes: settings.hiddenTypes,
    allowPermanentDelete: settings.allowPermanentDelete,
    hiddenProviders: settings.hiddenProviders,
    ownPacksEnabled: settings.ownPacksEnabled,
    panelUrl: settings.panelUrl,
    modCheck: settings.modCheck,
    modsAlwaysKept: settings.modsAlwaysKept,
    modsAlwaysRemoved: settings.modsAlwaysRemoved,
  };
}

export default function SettingsPage() { // Admin > Extensions > Minecraft Installer > Configure
  const { addToast } = useToast();
  const [loaded, setLoaded] = useState(false);
  const [saving, setSaving] = useState(false);
  const [keySet, setKeySet] = useState(false);
  const [removeKey, setRemoveKey] = useState(false);
  const [defaultAgent, setDefaultAgent] = useState('');
  const [types, setTypes] = useState<{ id: string; name: string; group: string }[]>([]);
  const [providers, setProviders] = useState<{ id: string; name: string }[]>([]);
  const [eggs, setEggs] = useState<{ uuid: string; name: string; nest: string; java: boolean }[]>([]);
  const [defaultPanelUrl, setDefaultPanelUrl] = useState('');
  const [keyCheck, setKeyCheck] = useState<{ works: boolean; problem: string | null } | 'running' | null>(null);

  const form = useForm<Values>({
    initialValues: {
      versionsEnabled: true,
      modpacksEnabled: true,
      modsEnabled: true,
      pluginsEnabled: true,
      spigotEnabled: true,
      eggs: [],
      mcjarsUrl: '',
      installerImage: '',
      userAgent: '',
      curseforgeKey: '',
      hiddenTypes: [],
      allowPermanentDelete: false,
      hiddenProviders: [],
      ownPacksEnabled: true,
      panelUrl: '',
      modCheck: 'normal',
      modsAlwaysKept: [],
      modsAlwaysRemoved: [],
    },
    validateInputOnBlur: true,
    validate: {
      mcjarsUrl: (value) => (/^https:\/\/[^\s/]+(\/\S*)?$/.test(value.trim()) ? null : 'Enter an https:// address.'),
      installerImage: (value) =>
        /^[a-z0-9][a-z0-9._/:@-]{1,254}~?$/i.test(value.trim()) ? null : 'Enter an image name such as python:3.13-slim.',
      userAgent: (value) =>
        value.trim() === '' || /^[\x20-\x7e]{1,120}$/.test(value.trim()) ? null : 'Use up to 120 plain characters.',
      panelUrl: (value) =>
        value.trim() === '' || /^https?:\/\/[^\s/?#@]+(\/[^\s?#]*)?$/.test(value.trim())
          ? null
          : 'Enter an address such as https://panel.example.com, or leave it empty.',
      modsAlwaysKept: (value) =>
        value.every((entry) => MOD_PATTERN.test(entry)) ? null : 'Use mod ids or file names; * stands for any text.',
      modsAlwaysRemoved: (value) =>
        value.every((entry) => MOD_PATTERN.test(entry)) ? null : 'Use mod ids or file names; * stands for any text.',
    },
  });

  const apply = (settings: Settings) => {
    const values = valuesOf(settings);
    form.setValues(values);
    form.resetDirty(values);
    setKeySet(settings.curseforgeKeySet);
    setRemoveKey(false);
    setDefaultAgent(settings.defaultUserAgent);
    setDefaultPanelUrl(settings.defaultPanelUrl);
    setKeyCheck(null);
  };

  const testKey = () => {
    setKeyCheck('running');
    checkCurseforgeKey()
      .then(setKeyCheck)
      .catch((error) => setKeyCheck({ works: false, problem: httpErrorToHuman(error) }));
  };

  useEffect(() => {
    getSettings()
      .then(({ settings, types, providers, eggs }) => {
        apply(settings);
        setEggs(eggs);
        setTypes(types);
        setProviders(providers);
        setLoaded(true);
      })
      .catch((error) => addToast(httpErrorToHuman(error), 'error'));
  }, []);

  const save = (values: Values) => {
    setSaving(true);
    const { curseforgeKey, ...rest } = values;
    const key = removeKey ? '' : curseforgeKey.trim() === '' ? undefined : curseforgeKey.trim(); // empty field keeps the stored key, removing it has its own switch

    updateSettings({ ...rest, curseforgeKey: key })
      .then((settings) => {
        apply(settings);
        addToast('Settings saved.', 'success');
      })
      .catch((error) => addToast(httpErrorToHuman(error), 'error'))
      .finally(() => setSaving(false));
  };

  const groups = [...new Set(types.map((type) => type.group))];
  const nests = [...new Set(eggs.map((egg) => egg.nest))];

  return (
    <form onSubmit={form.onSubmit(save)}>
      <Stack>
        <TitleCard title='Servers'>
          <Stack>
            <MultiSelect
              label='Server types the pages are for'
              description='The Versions, Modpacks, Mods and Plugins pages show on servers of these server types (eggs) and on no others, whatever start command a server has. Leave this empty to show them on every server whose own start command, or whose server type, starts Java.'
              placeholder={form.values.eggs.length === 0 ? 'Every server type that starts Java' : undefined}
              searchable
              clearable
              data={nests.map((nest) => ({
                group: nest || 'Other',
                items: eggs
                  .filter((egg) => egg.nest === nest)
                  .map((egg) => ({ // group goes in the label too since a picked entry shows without its group heading
                    value: egg.uuid,
                    label: `${egg.name} · ${nest || 'Other'}${egg.java ? '' : ' · does not start Java'}`,
                  })),
              }))}
              {...form.getInputProps('eggs')}
            />
            <Text size='xs' c='dimmed'>
              A server that starts with a script or a line typed in by hand (./run.sh, a fixed path to one Forge
              version) can install from the pages too: once the install has gone through, the server is put back on its
              server type's own start command, and the command it had is written to the server's activity. Nothing is
              changed on a server until someone installs on it.
            </Text>
          </Stack>
        </TitleCard>

        <TitleCard title='Pages'>
          <Stack>
            <Switch
              label='Versions page'
              description='Lets customers install and change server software: Paper, Fabric, Forge, NeoForge, Velocity and the rest of the catalogue.'
              {...form.getInputProps('versionsEnabled', { type: 'checkbox' })}
            />
            <Switch
              label='Modpacks page'
              description='Lets customers browse and install modpacks.'
              {...form.getInputProps('modpacksEnabled', { type: 'checkbox' })}
            />
            <Switch
              label='Mods page'
              description='Lets customers add, update, switch off and remove single mods on a modded server, from Modrinth and CurseForge. On a server that cannot load mods the page says so instead.'
              {...form.getInputProps('modsEnabled', { type: 'checkbox' })}
            />
            <Switch
              label='Plugins page'
              description='The same for plugins, from Modrinth, Hangar, SpigotMC and CurseForge. On a server that cannot load plugins (Forge, Fabric, vanilla) the page explains why and installs nothing.'
              {...form.getInputProps('pluginsEnabled', { type: 'checkbox' })}
            />
            <Switch
              label='Plugins from SpigotMC'
              description="SpigotMC only hands its files to people in a browser, so these come from the copy that Spiget, a public index of SpigotMC run by a third party, keeps of each free plugin. Each download is compared with the checksum Spiget's file store states; SpigotMC publishes none of its own. Switch this off to offer plugins from Modrinth, Hangar and CurseForge only."
              disabled={!form.values.pluginsEnabled}
              {...form.getInputProps('spigotEnabled', { type: 'checkbox' })}
            />
            <MultiSelect
              label='Server software not offered'
              description='Hidden from the Versions page and refused by its API. Useful for proxies or forks you do not want to support.'
              placeholder={form.values.hiddenTypes.length === 0 ? 'Everything is offered' : undefined}
              searchable
              clearable
              data={groups.map((group) => ({
                group: group.charAt(0).toUpperCase() + group.slice(1),
                items: types.filter((type) => type.group === group).map((type) => ({ value: type.id, label: type.name })),
              }))}
              {...form.getInputProps('hiddenTypes')}
            />
            {loaded && types.length === 0 && (
              <Text size='xs' c='dimmed'>
                The software catalogue could not be reached just now, so the list above is empty. Names already hidden
                stay hidden.
              </Text>
            )}
          </Stack>
        </TitleCard>

        <TitleCard title='Modpacks'>
          <Stack>
            <MultiSelect
              label='Catalogues not offered'
              description='Hidden from the Modpacks page and refused by its API.'
              placeholder={form.values.hiddenProviders.length === 0 ? 'Every catalogue is offered' : undefined}
              clearable
              data={providers.map((provider) => ({ value: provider.id, label: provider.name }))}
              {...form.getInputProps('hiddenProviders')}
            />
            <Switch
              label='Own packs'
              description='Lets customers install a pack from a file on their server, from a download link, or from a CurseForge profile code (the last needs the CurseForge key below). The panel never opens such a file or link itself: the node does, inside the install container.'
              {...form.getInputProps('ownPacksEnabled', { type: 'checkbox' })}
            />
            <Select
              label="Mods that only work in a player's own game"
              description='Packs made for players contain mods a server cannot load (minimaps, shaders, menus). When a server is built from such a pack, these are moved into the folder client-only-mods so the server starts. Nothing is deleted, and packs installed from their authors’ server files are never touched.'
              allowDeselect={false}
              data={[
                { value: 'normal', label: 'Set aside what the sources agree on (recommended)' },
                { value: 'careful', label: 'Set aside only what the mod itself declares' },
                { value: 'off', label: 'Do not check' },
              ]}
              {...form.getInputProps('modCheck')}
            />
            <TagsInput
              label='Mods never set aside'
              description='Mod ids or file names, for mods the check gets wrong on your servers. * stands for any text: journeymap*.'
              placeholder='Type one and press Enter'
              {...form.getInputProps('modsAlwaysKept')}
            />
            <TagsInput
              label='Mods always set aside'
              description='The same, for mods that must never run on a server.'
              placeholder='Type one and press Enter'
              {...form.getInputProps('modsAlwaysRemoved')}
            />
          </Stack>
        </TitleCard>

        <TitleCard title='Removing files'>
          <Stack>
            <Text size='sm'>
              Before an install, the customer sees every file and folder at the top of their server and ticks what to
              remove. Ticked items are moved to the server's trash, where they can be restored. If an install fails
              before it has changed anything, they are put back by themselves.
            </Text>
            <Switch
              label='On servers without a trash, allow deleting for good'
              description='When the trash is switched off for a server, ticked files can only be deleted permanently. Off: installs on such servers keep every file. On: customers can still remove files there, after confirming that they cannot be brought back.'
              {...form.getInputProps('allowPermanentDelete', { type: 'checkbox' })}
            />
          </Stack>
        </TitleCard>

        <TitleCard title='Downloads'>
          <Stack>
            <TextInput
              label='Software catalogue'
              description='The mcjars API the list of server software, versions and builds comes from.'
              placeholder='https://mcjars.app'
              {...form.getInputProps('mcjarsUrl')}
            />
            <TextInput
              label='Install image'
              description='The container image installs run in on the node. It needs Python 3.11 or newer and nothing else. When an installer needs Java (Forge, NeoForge, Quilt), a Java runtime is downloaded for that install only.'
              placeholder='python:3.13-slim'
              {...form.getInputProps('installerImage')}
            />
            <TextInput
              label='Name sent to download services'
              description='The User-Agent of every request the panel and the installs make. Modrinth and others ask for one that identifies the software. Leave empty for the neutral default, which names neither you nor this panel.'
              placeholder={defaultAgent}
              {...form.getInputProps('userAgent')}
            />
          </Stack>
        </TitleCard>

        <TitleCard title='CurseForge'>
          <Stack>
            <PasswordInput
              label='API key'
              description={
                keySet
                  ? 'A key is stored. It is never shown again, never sent to browsers and never sent to nodes. Leave this empty to keep it, or enter a new one to replace it.'
                  : 'No key is stored. CurseForge modpacks need one; keys are issued at console.curseforge.com. It stays on the panel: it is never sent to browsers or nodes.'
              }
              placeholder={keySet ? 'Stored - leave empty to keep it' : '$2a$10$...'}
              autoComplete='off'
              disabled={removeKey}
              {...form.getInputProps('curseforgeKey')}
            />
            {keySet && (
              <Switch
                label='Remove the stored key when saving'
                checked={removeKey}
                onChange={(event) => setRemoveKey(event.currentTarget.checked)}
              />
            )}
            {keySet && (
              <Group gap='sm'>
                <Button variant='default' size='xs' loading={keyCheck === 'running'} onClick={testKey}>
                  Test the stored key
                </Button>
                {keyCheck && keyCheck !== 'running' && (
                  <Text size='sm' c={keyCheck.works ? 'green' : 'red'}>
                    {keyCheck.works ? 'CurseForge accepts it.' : (keyCheck.problem ?? 'CurseForge does not accept it.')}
                  </Text>
                )}
              </Group>
            )}
            <TextInput
              label='Panel address for nodes'
              description='While a CurseForge pack installs, the node asks this panel where each of its files is, so the key never has to leave the panel. Nodes must be able to reach the panel at this address. Leave empty to use the address the panel is set up with.'
              placeholder={defaultPanelUrl}
              {...form.getInputProps('panelUrl')}
            />
          </Stack>
        </TitleCard>

        <Group>
          <Button type='submit' loading={saving} disabled={!loaded}>
            Save
          </Button>
        </Group>
      </Stack>
    </form>
  );
}
