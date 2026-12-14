import { Pagination } from '@mantine/core';
import { type UseQueryResult, useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import { useServerStore } from '@/stores/server.ts';
import { getChangelog, queryKeys } from '../../api/server.ts';
import RichText from '../../components/RichText.tsx';
import { shortDate, size, table } from '../../lib/format.ts';
import { loaderLabel, methodLabel, versionRange } from '../../lib/packs.ts';
import type { PackCard, Release, Releases } from '../../lib/schemas.ts';

const CHANNEL = table<string>({ beta: 'Beta', alpha: 'Alpha' });

function Changes({ pack, release }: { pack: PackCard; release: Release }) {
  const server = useServerStore((state) => state.server);
  const notes = useQuery({
    queryKey: queryKeys.changelog(pack.provider, pack.id, release.id),
    queryFn: () => getChangelog(server.uuid, pack.provider, pack.id, release.id),
    staleTime: 10 * 60 * 1000,
  });

  return (
    <div className='mci-scroll max-h-80 border-t border-(--mci-line) px-3 py-3'>
      {notes.isError ? (
        <span className='text-sm text-(--mci-bad)'>{httpErrorToHuman(notes.error)}</span>
      ) : !notes.data ? (
        <Spinner size={16} />
      ) : notes.data.content.trim() === '' ? (
        <span className='text-sm text-(--mci-dim)'>No change notes were written for this version.</span>
      ) : (
        <RichText body={notes.data} provider={pack.provider} />
      )}
    </div>
  );
}

interface Props {
  pack: PackCard;
  releases: UseQueryResult<Releases>;
  page: number;
  onPage: (page: number) => void;
  installedRelease: string | null; // the version the server's record names, if this pack is the installed one
  canInstall: boolean;
  onInstall: (release: Release) => void;
}

export default function ReleaseList({ pack, releases, page, onPage, installedRelease, canInstall, onInstall }: Props) { // a pack's versions newest first: what each is for, how it gets installed, changelog, and a button to install exactly that one
  const [open, setOpen] = useState<string | null>(null);

  if (releases.isError) return <Alert color='red'>{httpErrorToHuman(releases.error)}</Alert>;
  if (!releases.data) {
    return (
      <div className='flex justify-center py-12'>
        <Spinner />
      </div>
    );
  }
  if (releases.data.releases.length === 0) {
    return <p className='m-0 py-8 text-center text-sm text-(--mci-dim)'>This pack has no versions listed.</p>;
  }

  return (
    <div className='flex flex-col gap-3'>
      <ul className='m-0 list-none overflow-hidden rounded-lg border border-(--mci-line) p-0'>
        {releases.data.releases.map((release) => {
          const installed = release.id === installedRelease;
          const facts = [
            release.minecraft.length > 0 ? `Minecraft ${versionRange(release.minecraft)}` : null,
            release.loaders.length > 0
              ? `${release.loaders.map(loaderLabel).join(', ')}${release.loaderVersion ? ` ${release.loaderVersion}` : ''}`
              : null,
            shortDate(release.published) || null,
            release.size ? size(release.size) : null,
          ].filter(Boolean);

          return (
            <li key={release.id} className='border-b border-(--mci-line) bg-(--mci-raised) last:border-b-0'>
              <div className='flex flex-wrap items-center gap-x-4 gap-y-2 px-3 py-2.5'>
                <div className='min-w-0 flex-1 basis-64'>
                  <div className='flex items-center gap-2'>
                    <span className='truncate font-medium'>{release.name}</span>
                    {installed && (
                      <span className='shrink-0 rounded-sm bg-(--mci-accent-soft) px-1.5 py-px text-[11px] font-medium text-(--mci-accent)'>
                        Installed
                      </span>
                    )}
                    {CHANNEL[release.channel] && (
                      <span className='shrink-0 rounded-sm border border-(--mci-line) px-1.5 py-px text-[11px] text-(--mci-warn)'>
                        {CHANNEL[release.channel]}
                      </span>
                    )}
                  </div>
                  <div className='mci-num text-xs text-(--mci-dim)'>{facts.join(' · ')}</div>
                  {release.note && <div className='mt-0.5 text-xs text-(--mci-warn)'>{release.note}</div>}
                </div>
                <div className='flex items-center gap-3 text-xs'>
                  {release.method !== 'unavailable' && (
                    <span className='hidden text-(--mci-dim) sm:inline'>{methodLabel(release)}</span>
                  )}
                  {release.hasChangelog && (
                    <button
                      type='button'
                      aria-expanded={open === release.id}
                      className='cursor-pointer border-0 bg-transparent p-0 text-[length:inherit] text-inherit underline'
                      onClick={() => setOpen(open === release.id ? null : release.id)}
                    >
                      {open === release.id ? 'Hide changes' : 'Changes'}
                    </button>
                  )}
                  <Button
                    size='xs'
                    variant={installed ? 'default' : undefined}
                    disabled={!canInstall || release.method === 'unavailable'}
                    onClick={() => onInstall(release)}
                  >
                    {installed ? 'Reinstall' : 'Install'}
                  </Button>
                </div>
              </div>
              {open === release.id && <Changes pack={pack} release={release} />}
            </li>
          );
        })}
      </ul>

      {releases.data.pages > 1 && (
        <div className='flex justify-center'>
          <Pagination size='sm' total={releases.data.pages} value={page} onChange={onPage} />
        </div>
      )}
    </div>
  );
}
