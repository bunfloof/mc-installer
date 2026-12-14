import { faArrowLeft, faArrowUpRightFromSquare } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { useQuery } from '@tanstack/react-query';
import { type ReactNode, useState } from 'react';
import { Link, useLocation, useParams, useSearchParams } from 'react-router';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import Tabs from '@/elements/layout/Tabs.tsx';
import { useServerStore } from '@/stores/server.ts';
import { getPack, getReleases, queryKeys } from '../../api/server.ts';
import PackIcon from '../../components/PackIcon.tsx';
import RichText from '../../components/RichText.tsx';
import { shortDate } from '../../lib/format.ts';
import { defaultRelease, loaderLabel, memoryLabel, PROVIDER_NAMES, versionRange } from '../../lib/packs.ts';
import { type Overview, providerIdSchema, type ProvidersResponse, type Release } from '../../lib/schemas.ts';
import Gallery from './Gallery.tsx';
import PackInstallDialog from './PackInstallDialog.tsx';
import { isInstalledPack, useModpacksPath } from './paths.ts';
import ReleaseList from './ReleaseList.tsx';

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className='min-w-0'>
      <dt className='text-[11px] tracking-wide text-(--mci-dim) uppercase'>{label}</dt>
      <dd className='mci-num m-0 text-sm break-words'>{children}</dd>
    </div>
  );
}

export default function PackPage({ overview, catalogue }: { overview: Overview; catalogue: ProvidersResponse }) { // one pack: what it is, screenshots, versions, install button
  const server = useServerStore((state) => state.server);
  const params = useParams();
  const location = useLocation();
  const base = useModpacksPath();
  const [searchParams, setSearchParams] = useSearchParams();
  const [target, setTarget] = useState<Release | null>(null);
  const [releasePage, setReleasePage] = useState(1);

  const parsed = providerIdSchema.safeParse(params.provider);
  const provider = parsed.success ? catalogue.providers.find((entry) => entry.id === parsed.data) : undefined;
  const id = params.pack ?? '';

  const page = useQuery({
    queryKey: queryKeys.pack(provider?.id ?? '', id),
    queryFn: () => getPack(server.uuid, provider!.id, id),
    enabled: provider !== undefined,
    staleTime: 5 * 60 * 1000,
    retry: false,
  });
  const releases = useQuery({
    queryKey: [...queryKeys.releases(provider?.id ?? '', id), releasePage],
    queryFn: () => getReleases(server.uuid, provider!.id, id, releasePage),
    enabled: provider !== undefined && page.isSuccess,
    placeholderData: (previous, previousQuery) => // keep the list while the next page loads, never another pack's
      previousQuery?.queryKey[2] === provider?.id && previousQuery?.queryKey[3] === id ? previous : undefined,
    staleTime: 5 * 60 * 1000,
  });
  const newest = useQuery({ // top button installs the newest version, whatever page of the list is open
    queryKey: [...queryKeys.releases(provider?.id ?? '', id), 1],
    queryFn: () => getReleases(server.uuid, provider!.id, id, 1),
    enabled: provider !== undefined && page.isSuccess,
    staleTime: 5 * 60 * 1000,
  });

  const list = (location.state as { list?: string } | null)?.list ?? `${base}/${params.provider ?? ''}`; // back to the list this pack was opened from, as it was, otherwise its catalogue
  const back = (
    <Link to={list} className='inline-flex items-center gap-1.5 text-sm text-(--mci-dim) no-underline hover:underline'>
      <FontAwesomeIcon icon={faArrowLeft} className='text-xs' />
      {provider ? `${provider.name} packs` : 'Modpacks'}
    </Link>
  );

  if (!provider) {
    return (
      <div className='flex flex-col items-start gap-3'>
        {back}
        <Alert color='yellow'>That catalogue is not available here.</Alert>
      </div>
    );
  }
  if (page.isError) {
    return (
      <div className='flex flex-col items-start gap-3'>
        {back}
        <Alert color='red'>{httpErrorToHuman(page.error)}</Alert>
      </div>
    );
  }
  if (!page.data) {
    return (
      <div className='flex flex-col gap-3'>
        {back}
        <div className='flex justify-center py-16'>
          <Spinner />
        </div>
      </div>
    );
  }

  const { pack, body, gallery, links, website, license, followers, memory } = page.data;
  const tab = searchParams.get('tab') === 'versions' ? 'versions' : 'overview';
  const suggested = newest.data ? defaultRelease(newest.data.releases) : null;
  const canInstall = overview.canInstall && overview.start !== null;
  const installedHere = isInstalledPack(overview.installed, pack.provider, pack.id);
  const installedRelease = installedHere ? (overview.installed?.origin.release ?? null) : null;

  return (
    <div className='flex flex-col gap-4'>
      <div>{back}</div>
      <PackInstallDialog pack={pack} release={target} memory={memory} overview={overview} onClose={() => setTarget(null)} />

      <header className='flex flex-wrap items-start gap-x-4 gap-y-3'>
        <PackIcon url={pack.icon} name={pack.name} size={80} />
        <div className='min-w-0 flex-1 basis-48'>
          <h2 className='m-0 flex flex-wrap items-center gap-x-2 text-xl leading-tight font-semibold'>
            {pack.name}
            {installedHere && (
              <span className='rounded-sm bg-(--mci-accent-soft) px-1.5 py-px text-[11px] font-medium text-(--mci-accent)'>
                Installed
              </span>
            )}
          </h2>
          <p className='m-0 mt-0.5 text-xs text-(--mci-dim)'>
            {pack.author ? `by ${pack.author} · ` : ''}
            {website ? (
              <a href={website} target='_blank' rel='noreferrer noopener' className='whitespace-nowrap text-inherit underline'>
                {PROVIDER_NAMES[pack.provider]} <FontAwesomeIcon icon={faArrowUpRightFromSquare} className='text-[10px]' />
              </a>
            ) : (
              PROVIDER_NAMES[pack.provider]
            )}
          </p>
          {pack.summary && <p className='m-0 mt-1.5 text-sm text-(--mci-dim)'>{pack.summary}</p>}
        </div>
        <div className='flex w-full flex-col items-stretch gap-1 sm:w-auto sm:items-end'>
          <Button
            loading={newest.isLoading}
            disabled={!canInstall || !suggested}
            onClick={() => {
              if (suggested) setTarget(suggested);
            }}
          >
            {installedHere && suggested?.id === installedRelease ? 'Reinstall' : 'Install'}
          </Button>
          <span className='mci-num max-w-64 truncate text-xs text-(--mci-dim)'>
            {!overview.canInstall
              ? 'You are not allowed to install on this server.'
              : suggested
                ? `Newest: ${suggested.name}`
                : newest.data
                  ? (newest.data.releases[0]?.note ?? 'No version of it can be installed from here.')
                  : ''}
          </span>
        </div>
      </header>

      <Tabs
        value={tab}
        onChange={(value) => {
          const next = new URLSearchParams(searchParams);
          if (value === 'versions') next.set('tab', 'versions');
          else next.delete('tab');
          setSearchParams(next, { replace: true, state: location.state });
        }}
      >
        <Tabs.List>
          <Tabs.Tab value='overview'>Overview</Tabs.Tab>
          <Tabs.Tab value='versions'>Versions</Tabs.Tab>
        </Tabs.List>
      </Tabs>

      {tab === 'versions' ? (
        <ReleaseList
          pack={pack}
          releases={releases}
          page={releasePage}
          onPage={setReleasePage}
          installedRelease={installedRelease}
          canInstall={canInstall}
          onInstall={setTarget}
        />
      ) : (
        <div className='grid grid-cols-1 gap-x-8 gap-y-5 lg:grid-cols-[minmax(0,1fr)_15rem]'>
          <div className='flex min-w-0 flex-col gap-4'>
            <Gallery pictures={gallery} />
            {body.content.trim() === '' ? (
              <p className='m-0 text-sm text-(--mci-dim)'>Its authors wrote no description.</p>
            ) : (
              <RichText body={body} provider={pack.provider} />
            )}
          </div>

          <aside className='flex flex-col gap-4 lg:border-l lg:border-(--mci-line) lg:pl-6'>
            <dl className='m-0 grid grid-cols-2 gap-x-6 gap-y-3 lg:grid-cols-1'>
              {pack.minecraft.length > 0 && <Fact label='Minecraft'>{versionRange(pack.minecraft)}</Fact>}
              {pack.loaders.length > 0 && <Fact label='Mod loader'>{pack.loaders.map(loaderLabel).join(', ')}</Fact>}
              {pack.downloads !== null && pack.downloads > 0 && (
                <Fact label='Downloads'>{pack.downloads.toLocaleString()}</Fact>
              )}
              {followers !== null && followers > 0 && <Fact label='Followers'>{followers.toLocaleString()}</Fact>}
              {pack.updated && <Fact label='Updated'>{shortDate(pack.updated)}</Fact>}
              {memory && (
                <Fact label='Memory'>
                  {memoryLabel(memory.recommended)} recommended
                  {memory.minimum > 0 && memory.minimum < memory.recommended
                    ? `, ${memoryLabel(memory.minimum)} at least`
                    : ''}
                </Fact>
              )}
              {license && <Fact label='Licence'>{license}</Fact>}
            </dl>
            {links.length > 0 && (
              <ul className='m-0 flex list-none flex-wrap gap-x-4 gap-y-1 p-0 text-sm lg:flex-col'>
                {links.map((link) => (
                  <li key={`${link.name}${link.url}`}>
                    <a href={link.url} target='_blank' rel='noreferrer noopener nofollow' className='text-inherit underline'>
                      {link.name}
                    </a>
                  </li>
                ))}
              </ul>
            )}
            {pack.tags.length > 0 && (
              <ul className='m-0 flex list-none flex-wrap gap-1 p-0'>
                {pack.tags.slice(0, 12).map((tag) => (
                  <li key={tag} className='rounded-sm border border-(--mci-line) px-1.5 py-px text-[11px] text-(--mci-dim)'>
                    {tag}
                  </li>
                ))}
              </ul>
            )}
          </aside>
        </div>
      )}
    </div>
  );
}
