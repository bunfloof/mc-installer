import { useQueryClient } from '@tanstack/react-query';
import { useEffect, useState } from 'react';
import { useNavigate, useParams } from 'react-router';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import Select from '@/elements/input/Select.tsx';
import { Modal } from '@/elements/modals/Modal.tsx';
import { useToast } from '@/providers/ToastProvider.tsx';
import { useServerStore } from '@/stores/server.ts';
import { choosePlatform, contentKeys } from '../../api/content.ts';
import { loaderNames, loads, platformName, WORDS } from '../../lib/content.ts';
import type { ContentOverview, Kind, Platform } from '../../lib/contentSchemas.ts';
import { useContent } from './context.ts';
import { table } from '../../lib/format.ts';

const HOW_KNOWN = table<string>({
  chosen: 'as you told this page',
  installed: 'installed from this panel',
  detected: 'recognised by its server file',
  files: 'going by the files in its folder',
});

function explanation(platform: Platform, kind: Kind): { title: string; text: string } { // why this page has nothing for the server and where to go instead
  const name = platform.softwareName ?? 'This server';
  const hasMods = platform.mods.length > 0;
  const hasPlugins = platform.plugins.length > 0;

  if (kind === 'plugins') {
    if (hasMods) {
      return {
        title: `${name} does not load plugins`,
        text: `This server runs ${name}, which loads mods, not plugins. Plugins are made for servers such as Paper and Purpur, and a plugin put into a ${name} server does nothing. A mod that does the same job often exists.`,
      };
    }
    return {
      title: `${name} does not load plugins`,
      text: `This server runs ${name}, which loads neither plugins nor mods. To use plugins, put Paper or Purpur on the server first.`,
    };
  }

  if (platform.proxy) {
    return {
      title: `${name} does not load mods`,
      text: `This server runs ${name}, a proxy that players pass through on their way to other servers. It loads its own plugins, not mods.`,
    };
  }
  if (hasPlugins) {
    return {
      title: `${name} does not load mods`,
      text: `This server runs ${name}, which loads plugins, not mods. Mods are made for modded servers such as Fabric, Forge and NeoForge, and a mod put into a ${name} server does nothing. A plugin that does the same job often exists.`,
    };
  }
  return {
    title: `${name} does not load mods`,
    text: `This server runs ${name}, which loads neither mods nor plugins. To use mods, put Fabric, Forge or NeoForge on the server first.`,
  };
}

function ChooseDialog({ opened, onClose, overview }: { opened: boolean; onClose: () => void; overview: ContentOverview }) {
  const server = useServerStore((state) => state.server);
  const queryClient = useQueryClient();
  const { addToast } = useToast();
  const { platform } = overview;
  const [software, setSoftware] = useState<string | null>(null);
  const [minecraft, setMinecraft] = useState<string | null>(null);
  const [saving, setSaving] = useState<'save' | 'forget' | null>(null);

  useEffect(() => {
    if (!opened) return;
    setSoftware(overview.software.some((entry) => entry.id === platform.software) ? platform.software : null);
    setMinecraft(platform.minecraft);
  }, [opened]);

  const picked = overview.software.find((entry) => entry.id === software);
  const groups = [
    { group: 'Loads plugins', items: overview.software.filter((entry) => entry.plugins && !entry.mods && !entry.proxy) },
    { group: 'Loads mods', items: overview.software.filter((entry) => entry.mods && !entry.plugins) },
    { group: 'Loads mods and plugins', items: overview.software.filter((entry) => entry.mods && entry.plugins) },
    { group: 'Proxies', items: overview.software.filter((entry) => entry.proxy) },
    { group: 'Loads neither', items: overview.software.filter((entry) => !entry.mods && !entry.plugins) },
  ]
    .filter((group) => group.items.length > 0)
    .map((group) => ({ group: group.group, items: group.items.map((entry) => ({ value: entry.id, label: entry.name })) }));

  const send = (how: 'save' | 'forget') => {
    setSaving(how);
    choosePlatform(server.uuid, how === 'save' ? software : null, how === 'save' && !picked?.proxy ? minecraft : null)
      .then(async () => {
        await queryClient.invalidateQueries({ queryKey: contentKeys.all(server.uuid) }); // everything on these pages hangs on this
        onClose();
      })
      .catch((error) => addToast(httpErrorToHuman(error), 'error'))
      .finally(() => setSaving(null));
  };

  return (
    <Modal opened={opened} onClose={saving ? () => {} : onClose} title='What this server runs'>
      <div className='mci flex flex-col gap-4'>
        <p className='m-0 text-sm text-(--mci-dim)'>
          The Mods and Plugins pages offer what fits the server software and Minecraft version named here. Saying so
          changes nothing on the server itself.
        </p>
        <Select
          label='Server software'
          placeholder='Choose'
          searchable
          value={software}
          onChange={setSoftware}
          data={groups}
        />
        {!picked?.proxy && (
          <Select
            label='Minecraft version'
            placeholder={overview.minecraft.length > 0 ? 'Choose' : 'The list of versions is not available right now'}
            searchable
            clearable
            disabled={overview.minecraft.length === 0}
            value={minecraft}
            onChange={setMinecraft}
            data={
              minecraft && !overview.minecraft.includes(minecraft) ? [minecraft, ...overview.minecraft] : overview.minecraft
            }
          />
        )}
        <div className='flex flex-wrap items-center justify-between gap-2'>
          {platform.knownFrom === 'chosen' ? (
            <Button variant='subtle' loading={saving === 'forget'} disabled={saving === 'save'} onClick={() => send('forget')}>
              Work it out again
            </Button>
          ) : (
            <span />
          )}
          <div className='flex gap-2'>
            <Button variant='default' disabled={saving !== null} onClick={onClose}>
              Cancel
            </Button>
            <Button loading={saving === 'save'} disabled={!software || saving === 'forget'} onClick={() => send('save')}>
              Save
            </Button>
          </div>
        </div>
      </div>
    </Modal>
  );
}

export default function PlatformBar() { // what the server runs, what that means for this page, and how to fix it
  const { kind, overview } = useContent();
  const params = useParams();
  const navigate = useNavigate();
  const server = useServerStore((state) => state.server);
  const [choosing, setChoosing] = useState(false);
  const { platform } = overview;
  const root = `/server/${params.id ?? server.uuidShort}`;
  const words = WORDS[kind];
  const able = loads(platform, kind);

  const correct = overview.canChoose && (
    <button
      type='button'
      className='cursor-pointer border-0 bg-transparent p-0 text-[length:inherit] text-inherit underline'
      onClick={() => setChoosing(true)}
    >
      {platform.software ? 'Not right?' : 'Say what it runs'}
    </button>
  );
  const dialog = <ChooseDialog opened={choosing} onClose={() => setChoosing(false)} overview={overview} />;

  if (able === null) {
    return (
      <>
        {dialog}
        <Alert color='yellow' title='This page could not tell what the server runs'>
          <div className='flex flex-col items-start gap-2'>
            <span>
              So it cannot tell which {words.many} fit, or whether the server loads {words.many} at all. Everything is
              offered until it knows.
            </span>
            {overview.canChoose && (
              <Button size='xs' onClick={() => setChoosing(true)}>
                Say what it runs
              </Button>
            )}
          </div>
        </Alert>
      </>
    );
  }

  if (!able) {
    const { title, text } = explanation(platform, kind);
    const other: Kind = kind === 'mods' ? 'plugins' : 'mods';
    const otherLoads = loads(platform, other) === true && (other === 'mods' ? overview.modsEnabled : overview.pluginsEnabled);

    return (
      <>
        {dialog}
        <section className='flex flex-col items-start gap-3 rounded-lg border border-(--mci-line) bg-(--mci-raised) p-4'>
          <h2 className='m-0 text-base font-semibold'>{title}</h2>
          <p className='m-0 max-w-prose text-sm text-(--mci-dim)'>{text}</p>
          <div className='flex flex-wrap gap-2'>
            {otherLoads && (
              <Button size='xs' onClick={() => navigate(`${root}/${other}`)}>
                Go to {WORDS[other].title}
              </Button>
            )}
            {overview.versionsEnabled && (
              <Button size='xs' variant={otherLoads ? 'default' : undefined} onClick={() => navigate(`${root}/versions`)}>
                Change the server software
              </Button>
            )}
          </div>
          {correct && <p className='m-0 text-xs text-(--mci-dim)'>The server does run something else? {correct}</p>}
        </section>
      </>
    );
  }

  const made = kind === 'mods' ? platform.mods : platform.plugins;

  return (
    <>
      {dialog}
      <p className='m-0 text-sm text-(--mci-dim)'>
        This server runs <strong className='font-medium text-(--mantine-color-text)'>{platformName(platform)}</strong>
        {platform.pack ? ` with the pack ${platform.pack}` : ''}
        {platform.knownFrom && HOW_KNOWN[platform.knownFrom] ? ` (${HOW_KNOWN[platform.knownFrom]})` : ''}.{' '}
        {made.length > 1 || made[0] !== platform.software
          ? `${words.title} made for ${loaderNames(made)} work on it. `
          : ''}
        {correct}
      </p>
    </>
  );
}
