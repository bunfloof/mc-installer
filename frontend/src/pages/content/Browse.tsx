import { faDownload, faMagnifyingGlass } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { Pagination } from '@mantine/core';
import { useQuery } from '@tanstack/react-query';
import { useEffect, useRef, useState } from 'react';
import { Link, useLocation, useNavigate, useParams, useSearchParams } from 'react-router';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import Select from '@/elements/input/Select.tsx';
import Switch from '@/elements/input/Switch.tsx';
import TextInput from '@/elements/input/TextInput.tsx';
import Tabs from '@/elements/layout/Tabs.tsx';
import { useServerStore } from '@/stores/server.ts';
import { type ContentSearch, contentKeys, getCategories, searchContent } from '../../api/content.ts';
import PackIcon from '../../components/PackIcon.tsx';
import { installedFile, platformName, WORDS } from '../../lib/content.ts';
import type { Card, ContentFile } from '../../lib/contentSchemas.ts';
import { plural, shortDate } from '../../lib/format.ts';
import { compact } from '../../lib/packs.ts';
import { projectPath, useContent, useContentPath } from './context.ts';
import PageTabs from './PageTabs.tsx';

function Tile({ card, installed }: { card: Card; installed: ContentFile | undefined }) {
  const { kind, overview, install } = useContent();
  const base = useContentPath(kind);
  const location = useLocation();
  const clientOnly = kind === 'mods' && card.side === 'client';

  const facts = [card.updated ? shortDate(card.updated) : null, ...card.categories.slice(0, 2)].filter(Boolean);

  return (
    <div
      className={`relative flex gap-3 rounded-lg border bg-(--mci-raised) p-3 transition-colors hover:bg-(--mci-hover) ${
        installed ? 'border-(--mci-accent)' : 'border-(--mci-line)'
      }`}
    >
      <PackIcon url={card.icon} name={card.name} size={56} />
      <div className='flex min-w-0 flex-1 flex-col'>
        <div className='flex items-center gap-2'>
          {/* whole tile opens the project, the button sits on top of this link */}
          <Link
            to={projectPath(base, card.source, card.id)}
            state={{ list: `${location.pathname}${location.search}` }}
            className="truncate font-medium text-inherit no-underline after:absolute after:inset-0 after:content-[''] focus-visible:outline-2 focus-visible:outline-(--mci-accent)"
          >
            {card.name}
          </Link>
          {installed && (
            <span className='shrink-0 rounded-sm bg-(--mci-accent-soft) px-1.5 py-px text-[11px] font-medium text-(--mci-accent)'>
              On this server
            </span>
          )}
          {clientOnly && (
            <span
              className='shrink-0 rounded-sm border border-(--mci-line) px-1.5 py-px text-[11px] font-medium text-(--mci-warn)'
              title="Only works in a player's own game, not on a server"
            >
              For the player's game
            </span>
          )}
          {card.blocked && (
            <span
              className='shrink-0 rounded-sm border border-(--mci-line) px-1.5 py-px text-[11px] font-medium text-(--mci-dim)'
              title={card.blocked.why}
            >
              {card.blocked.label}
            </span>
          )}
        </div>
        {card.author && <div className='truncate text-xs text-(--mci-dim)'>by {card.author}</div>}
        {card.summary && <p className='mci-clamp-2 m-0 mt-1 text-sm text-(--mci-dim)'>{card.summary}</p>}
        <div className='mci-num mt-auto flex flex-wrap items-center gap-x-3 gap-y-0.5 pt-2 text-xs text-(--mci-dim)'>
          {card.downloads !== null && card.downloads > 0 && (
            <span title={`${card.downloads.toLocaleString()} downloads`}>
              <FontAwesomeIcon icon={faDownload} className='mr-1 text-[10px]' />
              {compact(card.downloads)}
            </span>
          )}
          {facts.map((fact) => (
            <span key={fact}>{fact}</span>
          ))}
        </div>
      </div>
      {!installed && !card.blocked && overview.canInstall && (
        <div className='relative z-10 shrink-0 self-center'>
          <Button
            size='xs'
            variant={clientOnly ? 'default' : 'light'}
            disabled={overview.busy}
            onClick={() => install({ source: card.source, project: card.id, version: null, name: card.name })}
          >
            Install
          </Button>
        </div>
      )}
    </div>
  );
}

export default function Browse() { // one catalogue, narrowed to what the server runs unless the customer says otherwise. the search lives in the url so back works
  const { kind, overview } = useContent();
  const server = useServerStore((state) => state.server);
  const params = useParams();
  const navigate = useNavigate();
  const base = useContentPath(kind);
  const [searchParams, setSearchParams] = useSearchParams();
  const top = useRef<HTMLDivElement>(null);
  const words = WORDS[kind];
  const { platform } = overview;

  const source = params.source
    ? overview.sources.find((entry) => entry.id === params.source)
    : (overview.sources.find((entry) => entry.unavailable === '') ?? overview.sources[0]);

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

  const usable = source !== undefined && source.unavailable === '';
  const categories = useQuery({
    queryKey: contentKeys.categories(kind, source?.id ?? 'modrinth'),
    queryFn: () => getCategories(server.uuid, kind, source!.id),
    enabled: usable,
    staleTime: 60 * 60 * 1000,
  });

  const client = searchParams.get('client');
  const defaultSort = // default order when the customer hasn't picked one. modrinth's relevance needs words, so with none it's most downloaded first
    source?.id === 'modrinth' ? (query === '' ? 'downloads' : 'relevance') : (source?.sorts[0]?.id ?? null);
  const search: ContentSearch = {
    source: source?.id ?? 'modrinth',
    query,
    page: Math.max(1, Math.floor(Number(searchParams.get('page'))) || 1),
    sort: source?.sorts.some((sort) => sort.id === searchParams.get('sort')) ? searchParams.get('sort') : defaultSort,
    category: categories.data?.some((category) => category.id === searchParams.get('category'))
      ? searchParams.get('category')
      : null,
    everything: platform.software !== null && searchParams.get('any') === '1',
    client: kind === 'mods' && client !== null ? client === '1' : null,
  };
  const clientShown = search.client ?? query !== ''; // client side mods only show once they actually search, unless they say otherwise
  const platformKey = `${platform.software}|${platform.minecraft}`;

  const found = useQuery({
    queryKey: contentKeys.search(server.uuid, kind, platformKey, search),
    queryFn: () => searchContent(server.uuid, kind, search),
    enabled: usable,
    placeholderData: (previous, previousQuery) => // keep the list on screen while the next page/search loads, but never another catalogue's (its entries would sit under this tab)
      previousQuery?.queryKey[3] === kind && (previousQuery.queryKey[6] as ContentSearch | undefined)?.source === search.source
        ? previous
        : undefined,
    staleTime: 60 * 1000,
  });

  const openSource = (value: string | null) => {
    if (!value || value === source?.id) return;
    const kept = new URLSearchParams(); // the search text carries over, sort/category/page mean something else in the next catalogue
    for (const key of ['q', 'any', 'client']) {
      const current = searchParams.get(key);
      if (current) kept.set(key, current);
    }
    const rest = kept.toString();
    navigate(`${base}/browse/${value}${rest ? `?${rest}` : ''}`);
  };

  if (!source) {
    return (
      <div className='flex flex-col items-start gap-3'>
        <PageTabs current='browse' />
        <Alert color='yellow'>That catalogue is not available here.</Alert>
        <Link to={`${base}/browse`} className='text-sm underline'>
          Back to the {words.many}
        </Link>
      </div>
    );
  }

  const items = found.data?.items ?? [];
  const filtered = Boolean(search.query || search.category);

  return (
    <div className='flex flex-col gap-4'>
      <PageTabs current='browse' />

      <Tabs value={source.id} onChange={openSource}>
        <Tabs.List>
          {overview.sources.map((entry) => (
            <Tabs.Tab key={entry.id} value={entry.id}>
              {entry.name}
            </Tabs.Tab>
          ))}
        </Tabs.List>
      </Tabs>

      {source.unavailable !== '' ? (
        <Alert color='yellow'>{source.unavailable}</Alert>
      ) : (
        <>
          {source.note !== '' && <p className='m-0 text-xs text-(--mci-dim)'>{source.note}</p>}
          <div ref={top} className='flex scroll-mt-24 flex-wrap items-center gap-2'>
            <TextInput
              className='min-w-48 flex-1 basis-64'
              placeholder={`Search ${words.many} on ${source.name}`}
              aria-label={`Search ${words.many} on ${source.name}`}
              leftSection={<FontAwesomeIcon icon={faMagnifyingGlass} className='text-xs' />}
              value={text}
              onChange={(event) => setText(event.currentTarget.value)}
            />
            {(categories.data?.length ?? 0) > 0 && (
              <Select
                className='w-44'
                aria-label='Category'
                placeholder='Any category'
                searchable
                clearable
                value={search.category}
                onChange={(value) => change({ category: value })}
                data={categories.data!.map((category) => ({ value: category.id, label: category.name }))}
              />
            )}
            {source.sorts.length > 1 && (
              <Select
                className='w-44'
                aria-label='Sort by'
                allowDeselect={false}
                value={search.sort}
                onChange={(value) => change({ sort: value === defaultSort ? null : value })}
                data={source.sorts.map((sort) => ({ value: sort.id, label: sort.name }))}
              />
            )}
          </div>

          <div className='flex flex-wrap items-center gap-x-5 gap-y-2 text-xs text-(--mci-dim)'>
            {found.data?.total != null && (
              <span className='mci-num'>
                {plural(found.data.total, words.one)}
                {filtered ? ' match' : ''}
              </span>
            )}
            <span className='ml-auto flex flex-wrap items-center gap-x-5 gap-y-2'>
              {platform.software !== null && (
                <Switch
                  size='xs'
                  label={`Only for ${platformName(platform)}`}
                  checked={!search.everything}
                  onChange={(event) => change({ any: event.currentTarget.checked ? null : '1' })}
                />
              )}
              {kind === 'mods' && (
                <Switch
                  size='xs'
                  label="Also mods for the player's game only"
                  checked={clientShown}
                  onChange={(event) => change({ client: event.currentTarget.checked ? '1' : '0' })}
                />
              )}
            </span>
          </div>

          {found.isError ? (
            <Alert color='red'>{httpErrorToHuman(found.error)}</Alert>
          ) : !found.data ? (
            <div className='flex justify-center py-16'>
              <Spinner />
            </div>
          ) : items.length === 0 ? (
            <p className='m-0 py-10 text-center text-sm text-(--mci-dim)'>
              No {words.one} matches{!search.everything && platform.software ? ` for ${platformName(platform)}` : ''}.
              {filtered && (
                <>
                  {' '}
                  <button
                    type='button'
                    className='cursor-pointer border-0 bg-transparent p-0 text-inherit underline'
                    onClick={() => {
                      setText('');
                      change({ q: null, category: null });
                    }}
                  >
                    Clear the search
                  </button>
                </>
              )}
            </p>
          ) : (
            <div
              className={`grid grid-cols-[repeat(auto-fill,minmax(min(100%,24rem),1fr))] gap-2 transition-opacity ${
                found.isPlaceholderData ? 'opacity-60' : ''
              }`}
            >
              {items.map((card) => (
                <Tile key={`${card.source}${card.id}`} card={card} installed={installedFile(overview.files, card)} />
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
            {words.title}, pictures and descriptions come from{' '}
            <a href={source.homepage} target='_blank' rel='noreferrer noopener' className='text-inherit underline'>
              {source.name}
            </a>
            .
          </p>
        </>
      )}
    </div>
  );
}
