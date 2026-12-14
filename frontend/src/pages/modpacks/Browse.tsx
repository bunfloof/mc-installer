import { faMagnifyingGlass } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { Pagination } from '@mantine/core';
import { useQuery } from '@tanstack/react-query';
import { useEffect, useRef, useState } from 'react';
import { Link, Navigate, useParams, useSearchParams } from 'react-router';
import { httpErrorToHuman } from '@/api/axios.ts';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import Select from '@/elements/input/Select.tsx';
import Switch from '@/elements/input/Switch.tsx';
import TextInput from '@/elements/input/TextInput.tsx';
import { useServerStore } from '@/stores/server.ts';
import { type PackSearch, queryKeys, searchPacks } from '../../api/server.ts';
import { plural } from '../../lib/format.ts';
import { loaderLabel } from '../../lib/packs.ts';
import type { Overview, ProvidersResponse } from '../../lib/schemas.ts';
import InstalledPack from './InstalledPack.tsx';
import PackTile from './PackTile.tsx';
import { isInstalledPack, useModpacksPath } from './paths.ts';
import SourceTabs from './SourceTabs.tsx';

const LOADERS = ['forge', 'neoforge', 'fabric', 'quilt'];

export default function Browse({ overview, catalogue }: { overview: Overview; catalogue: ProvidersResponse }) { // one catalogue: search, filter, page through. the search lives in the url so back returns to the same list
  const server = useServerStore((state) => state.server);
  const params = useParams();
  const base = useModpacksPath();
  const [searchParams, setSearchParams] = useSearchParams();
  const top = useRef<HTMLDivElement>(null);

  const provider = params.provider
    ? catalogue.providers.find((entry) => entry.id === params.provider)
    : catalogue.providers[0];

  const query = searchParams.get('q') ?? '';
  const [text, setText] = useState(query);
  useEffect(() => setText(query), [query]); // url is the source of truth, follow it when it changes on its own (back button, another tab)

  const change = (changes: Record<string, string | null>, resetPage = true) => {
    const next = new URLSearchParams(searchParams);
    if (resetPage) next.delete('page');
    for (const [key, value] of Object.entries(changes)) {
      if (value === null || value === '') next.delete(key);
      else next.set(key, value);
    }
    setSearchParams(next, { replace: true });
  };

  useEffect(() => { // search as you type, a moment after the last key
    if (text.trim() === query) return;
    const timer = setTimeout(() => change({ q: text.trim() }), 350);
    return () => clearTimeout(timer);
  }, [text]);

  const search: PackSearch = {
    query,
    page: Math.max(1, Math.floor(Number(searchParams.get('page'))) || 1),
    minecraft: provider?.filterMinecraft ? searchParams.get('mc') : null,
    loader: provider?.filterLoader && LOADERS.includes(searchParams.get('loader') ?? '') ? searchParams.get('loader') : null,
    sort: provider?.sorts.some((sort) => sort.id === searchParams.get('sort')) ? searchParams.get('sort') : null,
    clientPacks: Boolean(provider?.hasClientPacks) && searchParams.get('all') === '1',
  };

  const found = useQuery({
    queryKey: queryKeys.packs(provider?.id ?? '', search),
    queryFn: () => searchPacks(server.uuid, provider!.id, search),
    enabled: provider !== undefined && provider.unavailable === '',
    placeholderData: (previous, previousQuery) => (previousQuery?.queryKey[2] === provider?.id ? previous : undefined), // keep the list while the next page/search loads, never another catalogue's (its packs would sit under this tab)
    staleTime: 60 * 1000,
  });

  if (!provider) {
    if (!params.provider && catalogue.ownPacks) return <Navigate to={`${base}/own`} replace />;
    return (
      <div className='flex flex-col items-start gap-3'>
        <Alert color='yellow'>
          {params.provider ? 'That catalogue is not available here.' : 'No modpack catalogue is switched on.'}
        </Alert>
        {params.provider && (
          <Link to={base} className='text-sm underline'>
            Back to the modpacks
          </Link>
        )}
      </div>
    );
  }

  const packs = found.data?.packs ?? [];
  const filtered = Boolean(search.minecraft || search.loader || search.query);
  const fixedSelection = provider.searchNeedsWords && search.query === '';

  return (
    <div className='flex flex-col gap-4'>
      <InstalledPack overview={overview} />
      <SourceTabs catalogue={catalogue} current={provider.id} />

      {provider.unavailable !== '' ? (
        <Alert color='yellow'>{provider.unavailable}</Alert>
      ) : (
        <>
          <div ref={top} className='flex scroll-mt-24 flex-wrap items-center gap-2'>
            <TextInput
              className='min-w-48 flex-1 basis-64'
              placeholder={`Search ${provider.name}`}
              aria-label={`Search ${provider.name}`}
              leftSection={<FontAwesomeIcon icon={faMagnifyingGlass} className='text-xs' />}
              value={text}
              onChange={(event) => setText(event.currentTarget.value)}
            />
            {provider.filterMinecraft && catalogue.minecraft.length > 0 && (
              <Select
                className='w-36'
                aria-label='Minecraft version'
                placeholder='Any version'
                searchable
                clearable
                value={search.minecraft}
                onChange={(value) => change({ mc: value })}
                data={catalogue.minecraft}
              />
            )}
            {provider.filterLoader && (
              <Select
                className='w-36'
                aria-label='Mod loader'
                placeholder='Any loader'
                clearable
                value={search.loader}
                onChange={(value) => change({ loader: value })}
                data={LOADERS.map((id) => ({ value: id, label: loaderLabel(id) }))}
              />
            )}
            {provider.sorts.length > 1 && (
              <Select
                className='w-44'
                aria-label='Sort by'
                allowDeselect={false}
                value={search.sort ?? provider.sorts[0].id}
                onChange={(value) => change({ sort: value === provider.sorts[0].id ? null : value })}
                data={provider.sorts.map((sort) => ({ value: sort.id, label: sort.name }))}
              />
            )}
          </div>

          <div className='flex flex-wrap items-center justify-between gap-x-4 gap-y-2 text-xs text-(--mci-dim) empty:hidden'>
            {(fixedSelection || found.data?.total != null) && (
              <span className='mci-num'>
                {fixedSelection
                  ? `${provider.name}'s own packs and what is popular there now. Search to find any other pack.`
                  : `${plural(found.data?.total ?? 0, 'pack')}${filtered ? ' match' : ''}`}
              </span>
            )}
            {provider.hasClientPacks && (
              <Switch
                size='xs'
                label='Also packs not marked as working on servers'
                checked={search.clientPacks}
                onChange={(event) => change({ all: event.currentTarget.checked ? '1' : null })}
                className='ml-auto'
              />
            )}
          </div>

          {found.isError ? (
            <Alert color='red'>{httpErrorToHuman(found.error)}</Alert>
          ) : !found.data ? (
            <div className='flex justify-center py-16'>
              <Spinner />
            </div>
          ) : packs.length === 0 ? (
            <p className='m-0 py-10 text-center text-sm text-(--mci-dim)'>
              No pack matches.
              {filtered && (
                <>
                  {' '}
                  <button
                    type='button'
                    className='cursor-pointer border-0 bg-transparent p-0 text-inherit underline'
                    onClick={() => {
                      setText('');
                      change({ q: null, mc: null, loader: null });
                    }}
                  >
                    Clear the search
                  </button>
                </>
              )}
            </p>
          ) : (
            <div
              className={`grid grid-cols-[repeat(auto-fill,minmax(min(100%,21rem),1fr))] gap-2 transition-opacity ${
                found.isPlaceholderData ? 'opacity-60' : ''
              }`}
            >
              {packs.map((pack) => (
                <PackTile
                  key={pack.id}
                  pack={pack}
                  installed={isInstalledPack(overview.installed, pack.provider, pack.id)}
                />
              ))}
            </div>
          )}

          {found.data && found.data.pages > 1 && (
            <div className='flex justify-center pt-1'>
              <Pagination
                size='sm'
                total={found.data.pages}
                value={Math.min(search.page, found.data.pages)}
                onChange={(page) => {
                  change({ page: page > 1 ? String(page) : null }, false);
                  top.current?.scrollIntoView({ block: 'start' });
                }}
              />
            </div>
          )}

          <p className='m-0 text-center text-xs text-(--mci-dim)'>
            Packs, pictures and descriptions come from{' '}
            <a href={provider.homepage} target='_blank' rel='noreferrer noopener' className='text-inherit underline'>
              {provider.name}
            </a>
            .
          </p>
        </>
      )}
    </div>
  );
}
