import { useQuery } from '@tanstack/react-query';
import { useEffect, useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import Select from '@/elements/input/Select.tsx';
import { useServerStore } from '@/stores/server.ts';
import { getBuilds, installSoftware, queryKeys } from '../../api/server.ts';
import InstallDialog, { Section } from '../../install/InstallDialog.tsx';
import { compareVersions, currentSoftware, shortDate, size } from '../../lib/format.ts';
import type { Build, ListedEntry, Overview, SoftwareType } from '../../lib/schemas.ts';
import type { InstallTarget } from './VersionsPage.tsx';

interface Props {
  target: InstallTarget | null;
  onClose: () => void;
  overview: Overview;
}

function buildLabel(build: Build, software: SoftwareType): string {
  const name = build.name.startsWith('#') ? `Build ${build.name.slice(1)}` : build.name; // paper calls its builds "#232", forge/fabric builds are loader versions
  const loader = software.byMinecraftVersion && build.projectVersion ? `${software.name} ${name}` : name;
  const date = shortDate(build.created);
  return [loader, build.experimental ? 'experimental' : null, date || null].filter(Boolean).join(' · ');
}

function isBukkitFamily(categories: string[]): boolean { // plugin only software: paper, spigot, purpur and forks
  return categories.includes('plugins') && !categories.includes('modded') && !categories.includes('proxy');
}

function WorldNotes({ // what this exact switch means for the worlds on the server. only says stuff that follows from the two versions and the folders that are actually there
  entries,
  target,
  overview,
}: {
  entries: ListedEntry[];
  target: InstallTarget;
  overview: Overview;
}) {
  const worlds = entries.filter((entry) => entry.kind === 'world' && entry.directory);
  if (worlds.length === 0) return null;

  const current = currentSoftware(overview.installed, overview.detected);
  const notes: string[] = [];

  if (
    target.software.byMinecraftVersion &&
    current?.minecraft &&
    /^\d/.test(current.minecraft) &&
    /^\d/.test(target.version) &&
    compareVersions(target.version, current.minecraft) < 0
  ) {
    notes.push(
      `This is older than what the server runs now (Minecraft ${current.minecraft}). Minecraft cannot open a world in an older version than the one it was last saved in: keep a backup, and remove the worlds below if you want ${target.version} to start with a new one.`,
    );
  }

  const split = worlds.filter((entry) => /_(nether|the_end)$/.test(entry.name)).map((entry) => entry.name);
  const proxy = target.software.categories.includes('proxy') || target.software.categories.includes('limbo');
  if (split.length > 0 && !proxy && !isBukkitFamily(target.software.categories)) {
    notes.push(
      `${split.join(' and ')} ${split.length === 1 ? 'is a folder' : 'are folders'} that Paper and Spigot keep the Nether and the End in. ${target.software.name} looks for those inside the main world folder, so it will make a new Nether and End. Nothing is lost: the folders stay where they are unless you tick them.`,
    );
  }

  if (proxy) {
    notes.push(
      `${target.software.name} is a proxy: it connects players to other servers and does not run a world itself. The worlds on this server will not be used by it.`,
    );
  }

  if (notes.length === 0) return null;
  return (
    <Alert color='yellow'>
      <ul className='m-0 flex list-none flex-col gap-1.5 p-0 text-sm'>
        {notes.map((note) => (
          <li key={note}>{note}</li>
        ))}
      </ul>
    </Alert>
  );
}

export default function SoftwareInstallDialog({ target, onClose, overview }: Props) { // software install dialog: pick a build, then the shared steps
  const server = useServerStore((state) => state.server);
  const [buildId, setBuildId] = useState<number | null>(null);
  const [showChanges, setShowChanges] = useState(false);

  const builds = useQuery({
    queryKey: queryKeys.builds(server.uuid, target?.software.id ?? '', target?.version ?? ''),
    queryFn: () => getBuilds(server.uuid, target!.software.id, target!.version),
    enabled: target !== null,
    staleTime: 60 * 1000,
  });

  useEffect(() => { // newest build first, that's what gets installed unless they pick another
    setShowChanges(false);
    setBuildId(builds.data?.builds[0]?.id ?? null);
  }, [builds.data, target?.software.id, target?.version]);

  if (!target) return null;

  const list = builds.data?.builds ?? [];
  const build = list.find((entry) => entry.id === buildId) ?? null;
  const proxy = target.software.categories.includes('proxy') || target.software.categories.includes('limbo');
  const title = `Install ${target.software.name} ${target.version}`;

  return (
    <InstallDialog
      opened
      onClose={onClose}
      title={title}
      purpose='software'
      overview={overview}
      java={builds.data?.java ?? null}
      ready={build !== null}
      askEula={!proxy}
      install={({ matchImage: _unused, ...options }) =>
        installSoftware(server.uuid, {
          software: target.software.id,
          version: target.version,
          build: build!.id,
          ...options,
        })
      }
    >
      {(entries) => (
        <>
          <Section label='Build'>
            {builds.isError ? (
              <Alert color='red'>{httpErrorToHuman(builds.error)}</Alert>
            ) : !builds.data ? (
              <div className='flex items-center gap-2 text-sm text-(--mci-dim)'>
                <Spinner size={16} /> Loading builds…
              </div>
            ) : list.length === 0 ? (
              <p className='m-0 text-sm text-(--mci-warn)'>
                No build of {target.software.name} {target.version} can be installed from here.
              </p>
            ) : (
              <div className='flex flex-col gap-1.5'>
                <Select
                  size='sm'
                  aria-label='Build'
                  searchable={list.length > 12}
                  value={build ? String(build.id) : null}
                  onChange={(value) => value && setBuildId(Number(value))}
                  data={list.map((entry, index) => ({
                    value: String(entry.id),
                    label: `${buildLabel(entry, target.software)}${index === 0 ? ' · newest' : ''}`,
                  }))}
                />
                {build && (
                  <div className='mci-num text-xs text-(--mci-dim)'>
                    {[
                      build.size > 0 ? `${size(build.size)} to download` : `Set up by ${target.software.name}'s own installer`,
                      build.experimental ? 'marked experimental by its makers' : null,
                    ]
                      .filter(Boolean)
                      .join(' · ')}
                    {build.changes.length > 0 && (
                      <>
                        {' · '}
                        <button
                          type='button'
                          className='cursor-pointer border-0 bg-transparent p-0 text-inherit underline'
                          onClick={() => setShowChanges((shown) => !shown)}
                        >
                          {showChanges ? 'Hide' : 'What changed in this build'}
                        </button>
                      </>
                    )}
                  </div>
                )}
                {build && showChanges && (
                  <ul className='mci-scroll m-0 max-h-32 list-disc rounded-md border border-(--mci-line) py-2 pr-3 pl-7 text-xs'>
                    {build.changes.map((change) => (
                      <li key={change}>{change}</li>
                    ))}
                  </ul>
                )}
              </div>
            )}
          </Section>
          {entries && <WorldNotes entries={entries} target={target} overview={overview} />}
        </>
      )}
    </InstallDialog>
  );
}
