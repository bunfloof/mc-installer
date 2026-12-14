import { useEffect, useState } from 'react';
import SegmentedControl from '@/elements/layout/SegmentedControl.tsx';
import { useServerStore } from '@/stores/server.ts';
import { installPack } from '../../api/server.ts';
import InstallDialog, { Section } from '../../install/InstallDialog.tsx';
import { shortDate, size } from '../../lib/format.ts';
import { javaChoice, loaderLabel, memoryLabel, versionRange } from '../../lib/packs.ts';
import type { Overview, PackCard, PackPage, Release } from '../../lib/schemas.ts';

interface Props {
  pack: PackCard;
  release: Release | null; // version to install, null closes the dialog
  memory: PackPage['memory']; // what the pack page says it needs, for versions that don't say
  overview: Overview;
  onClose: () => void;
}

function howItInstalls(release: Release, fromClientPack: boolean): string { // what the customer should know about how this version gets installed
  if (release.method === 'ftb') {
    return "Installed with Feed The Beast's own server installer, the way FTB sets its packs up.";
  }
  if (release.method === 'server_pack' && !fromClientPack) {
    return 'Installed from the server files its authors publish. They go on as they are: no mod is taken out.';
  }
  return (
    'This version comes without server files, so the server is built from the pack players install: ' +
    'its mods are downloaded one by one, and the ones that only work in a player’s own game (minimaps, shaders ' +
    'and the like) are set aside in a folder, not deleted. The page lists them afterwards.'
  );
}

export default function PackInstallDialog({ pack, release, memory, overview, onClose }: Props) { // install dialog for a catalogue pack version
  const server = useServerStore((state) => state.server);
  const [fromClientPack, setFromClientPack] = useState(false);

  useEffect(() => setFromClientPack(false), [release?.id]);

  if (!release) return null;

  const needs = release.memory ?? memory;
  const has = server.limits.memory; // MB, 0 = no limit
  const facts = [
    release.minecraft.length > 0 ? `Minecraft ${versionRange(release.minecraft)}` : null,
    release.loaders.length > 0
      ? `${release.loaders.map(loaderLabel).join(', ')}${release.loaderVersion ? ` ${release.loaderVersion}` : ''}`
      : null,
    shortDate(release.published) || null,
    release.size ? `${size(release.size)} to download` : null,
  ].filter(Boolean);

  return (
    <InstallDialog
      opened
      onClose={onClose}
      title={`Install ${pack.name}`}
      purpose='modpack'
      overview={overview}
      java={javaChoice(overview, release.java)}
      ready
      askEula
      install={(options) =>
        installPack(server.uuid, {
          source: {
            from: 'catalogue',
            provider: pack.provider,
            pack: pack.id,
            version: release.id,
            fromClientPack: release.clientPackPossible && fromClientPack,
          },
          ...options,
        })
      }
    >
      <Section label='Version'>
        <div className='flex flex-col gap-1.5'>
          <div className='text-sm font-medium'>{release.name}</div>
          <div className='mci-num text-xs text-(--mci-dim)'>{facts.join(' · ')}</div>
          {release.clientPackPossible && (
            <SegmentedControl
              fullWidth
              size='xs'
              className='mci-presets mt-1'
              value={fromClientPack ? 'client' : 'server'}
              onChange={(value) => setFromClientPack(value === 'client')}
              data={[
                { value: 'server', label: "Its authors' server files" },
                { value: 'client', label: "Build from the players' pack" },
              ]}
            />
          )}
          <p className='m-0 text-xs text-(--mci-dim)'>{howItInstalls(release, fromClientPack)}</p>
          {needs && has > 0 && has < needs.minimum ? (
            <p className='m-0 text-xs text-(--mci-warn)'>
              Its authors say it needs at least {memoryLabel(needs.minimum)} of memory
              {needs.recommended > needs.minimum ? ` and recommend ${memoryLabel(needs.recommended)}` : ''}. This server
              has {memoryLabel(has)}, so it may not start or may run badly.
            </p>
          ) : needs && has > 0 && has < needs.recommended ? (
            <p className='m-0 text-xs text-(--mci-dim)'>
              Its authors recommend {memoryLabel(needs.recommended)} of memory; this server has {memoryLabel(has)}.
            </p>
          ) : null}
        </div>
      </Section>
    </InstallDialog>
  );
}
