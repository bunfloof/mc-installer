import { faArrowLeft, faArrowUpRightFromSquare, faMagnifyingGlass } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { useQuery } from '@tanstack/react-query';
import { useMemo, useState } from 'react';
import { Link, useParams } from 'react-router';
import { httpErrorToHuman } from '@/api/axios.ts';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import Switch from '@/elements/input/Switch.tsx';
import TextInput from '@/elements/input/TextInput.tsx';
import { useServerStore } from '@/stores/server.ts';
import { getSoftwareVersions, queryKeys } from '../../api/server.ts';
import SoftwareIcon from '../../components/SoftwareIcon.tsx';
import { currentSoftware, shortDate } from '../../lib/format.ts';
import type { Overview, SoftwareType, SoftwareVersion } from '../../lib/schemas.ts';
import { runs } from './TypeGrid.tsx';
import type { InstallTarget } from './VersionsPage.tsx';

interface Props {
  overview: Overview;
  types: SoftwareType[];
  onInstall: (target: InstallTarget) => void;
}

function isRelease(version: SoftwareVersion): boolean {
  return version.kind.toUpperCase() === 'RELEASE';
}

export default function VersionGrid({ overview, types, onInstall }: Props) {
  const server = useServerStore((state) => state.server);
  const params = useParams();
  const id = (params.software ?? '').toUpperCase();
  const known = types.find((type) => type.id === id);

  const [search, setSearch] = useState('');
  const [snapshots, setSnapshots] = useState(false);

  const versions = useQuery({
    queryKey: queryKeys.versions(id),
    queryFn: () => getSoftwareVersions(server.uuid, id),
    enabled: known !== undefined,
    staleTime: 5 * 60 * 1000,
  });

  const current = currentSoftware(overview.installed, overview.detected, types);
  const installedVersion =
    current?.loader === id.toLowerCase() ? (known?.byMinecraftVersion ? current.minecraft : current.loaderVersion) : null;

  const all = versions.data?.versions ?? [];
  const hasSnapshots = all.some((version) => !isRelease(version));
  const hasReleases = all.some(isRelease);
  const shown = useMemo(() => {
    const needle = search.trim().toLowerCase();
    return all.filter(
      (version) =>
        (snapshots || !hasReleases || isRelease(version) || version.id === installedVersion) &&
        (needle === '' || version.id.toLowerCase().includes(needle)),
    );
  }, [all, search, snapshots, hasReleases, installedVersion]);

  if (!known) {
    return (
      <div className='flex flex-col items-start gap-3'>
        <Alert color='yellow'>That server software is not available here.</Alert>
        <Link to='..' relative='path' className='text-sm underline'>
          Back to all server software
        </Link>
      </div>
    );
  }

  const canInstall = overview.canInstall && overview.start !== null;

  return (
    <div className='flex flex-col gap-4'>
      <div>
        <Link to='..' relative='path' className='inline-flex items-center gap-1.5 text-sm text-(--mci-dim) no-underline hover:underline'>
          <FontAwesomeIcon icon={faArrowLeft} className='text-xs' />
          All server software
        </Link>
      </div>

      <header className='flex flex-wrap items-center gap-x-4 gap-y-3'>
        <SoftwareIcon url={known.icon} name={known.name} color={known.color} size={48} />
        <div className='min-w-0 flex-1 basis-64'>
          <h2 className='m-0 text-xl leading-tight font-semibold'>{known.name}</h2>
          <p className='m-0 text-sm text-(--mci-dim)'>
            {known.description}{' '}
            {known.homepage && (
              <a
                href={known.homepage}
                target='_blank'
                rel='noreferrer noopener'
                className='whitespace-nowrap text-inherit underline'
              >
                Website <FontAwesomeIcon icon={faArrowUpRightFromSquare} className='text-[10px]' />
              </a>
            )}
          </p>
          <p className='m-0 mt-0.5 text-xs text-(--mci-dim)'>
            {runs(known)}
            {known.deprecated ? ' · no longer updated by its makers' : ''}
            {known.experimental ? ' · experimental' : ''}
          </p>
        </div>
        <div className='flex flex-wrap items-center gap-3'>
          {hasSnapshots && hasReleases && (
            <Switch
              size='xs'
              label='Snapshots'
              checked={snapshots}
              onChange={(event) => setSnapshots(event.currentTarget.checked)}
            />
          )}
          <TextInput
            size='xs'
            className='w-44'
            placeholder='Find a version'
            aria-label='Find a version'
            leftSection={<FontAwesomeIcon icon={faMagnifyingGlass} className='text-xs' />}
            value={search}
            onChange={(event) => setSearch(event.currentTarget.value)}
          />
        </div>
      </header>

      {!overview.canInstall && (
        <p className='m-0 text-sm text-(--mci-dim)'>You can look, but you are not allowed to install on this server.</p>
      )}

      {versions.isError ? (
        <Alert color='red'>{httpErrorToHuman(versions.error)}</Alert>
      ) : !versions.data ? (
        <div className='flex justify-center py-12'>
          <Spinner />
        </div>
      ) : shown.length === 0 ? (
        <p className='m-0 py-8 text-center text-sm text-(--mci-dim)'>
          {all.length === 0 ? 'No versions are listed for this software.' : 'No version matches.'}
        </p>
      ) : (
        <div className='grid grid-cols-[repeat(auto-fill,minmax(9.5rem,1fr))] gap-2'>
          {shown.map((version) => {
            const installed = version.id === installedVersion;
            return (
              <button
                key={version.id}
                type='button'
                disabled={!canInstall}
                onClick={() => onInstall({ software: known, version: version.id })}
                className={`flex flex-col gap-1 rounded-lg border bg-(--mci-raised) px-3 py-2.5 text-left text-inherit transition-colors enabled:cursor-pointer enabled:hover:bg-(--mci-hover) focus-visible:outline-2 focus-visible:outline-(--mci-accent) ${
                  installed ? 'border-(--mci-accent)' : 'border-(--mci-line)'
                }`}
              >
                <span className='flex items-center gap-2'>
                  <span className='mci-num truncate text-base font-semibold'>{version.id}</span>
                  {installed && (
                    <span className='shrink-0 rounded-sm bg-(--mci-accent-soft) px-1.5 py-px text-[11px] font-medium text-(--mci-accent)'>
                      Installed
                    </span>
                  )}
                  {!isRelease(version) && (
                    <span className='shrink-0 rounded-sm border border-(--mci-line) px-1.5 py-px text-[11px] text-(--mci-warn)'>
                      Snapshot
                    </span>
                  )}
                </span>
                <span className='mci-num truncate text-xs text-(--mci-dim)'>
                  {[version.java ? `Java ${version.java}` : null, shortDate(version.created)]
                    .filter(Boolean)
                    .join(' · ')}
                </span>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
