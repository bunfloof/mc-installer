import { faArrowLeft, faArrowUpRightFromSquare } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { Pagination } from '@mantine/core';
import { useQuery } from '@tanstack/react-query';
import { type ReactNode, useState } from 'react';
import { Link, useLocation, useParams, useSearchParams } from 'react-router';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import Switch from '@/elements/input/Switch.tsx';
import Tabs from '@/elements/layout/Tabs.tsx';
import { useServerStore } from '@/stores/server.ts';
import { contentKeys, getProject, getProjectVersions } from '../../api/content.ts';
import PackIcon from '../../components/PackIcon.tsx';
import RichText from '../../components/RichText.tsx';
import { CHANNEL_NAMES, installedFile, loaderNames, platformName, SOURCE_NAMES, WORDS } from '../../lib/content.ts';
import { type ContentFile, type ContentVersion, type Project, sourceIdSchema } from '../../lib/contentSchemas.ts';
import { shortDate, siteOf, size } from '../../lib/format.ts';
import { versionRange } from '../../lib/packs.ts';
import { useContent, useContentPath } from './context.ts';

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className='min-w-0'>
      <dt className='text-[11px] tracking-wide text-(--mci-dim) uppercase'>{label}</dt>
      <dd className='mci-num m-0 text-sm break-words'>{children}</dd>
    </div>
  );
}

function Versions({ project, installed }: { project: Project; installed: ContentFile | undefined }) {
  const { kind, overview, install } = useContent();
  const server = useServerStore((state) => state.server);
  const { platform } = overview;
  const [page, setPage] = useState(1);
  const [everything, setEverything] = useState(false);
  const platformKey = `${platform.software}|${platform.minecraft}`;

  const versions = useQuery({
    queryKey: contentKeys.versions(server.uuid, kind, platformKey, project.source, project.id, page, everything),
    queryFn: () => getProjectVersions(server.uuid, kind, project.source, project.id, page, everything),
    placeholderData: (previous, previousQuery) => // keep the list while the next page loads, never another project's
      previousQuery?.queryKey[6] === project.source && previousQuery.queryKey[7] === project.id ? previous : undefined,
    staleTime: 5 * 60 * 1000,
  });

  const onServer = (version: ContentVersion) =>
    installed?.source === project.source && installed.versionId === version.id;

  return (
    <div className='flex flex-col gap-3'>
      {platform.software !== null && (
        <Switch
          size='xs'
          label={`Only versions for ${platformName(platform)}`}
          checked={!everything}
          onChange={(event) => {
            setEverything(!event.currentTarget.checked);
            setPage(1);
          }}
        />
      )}

      {versions.isError ? (
        <Alert color='red'>{httpErrorToHuman(versions.error)}</Alert>
      ) : !versions.data ? (
        <div className='flex justify-center py-12'>
          <Spinner />
        </div>
      ) : versions.data.versions.length === 0 ? (
        <p className='m-0 py-8 text-center text-sm text-(--mci-dim)'>
          {everything || platform.software === null
            ? 'No versions are listed.'
            : `${project.name} has no version for ${platformName(platform)}.`}
        </p>
      ) : (
        <ul
          className={`m-0 list-none overflow-hidden rounded-lg border border-(--mci-line) p-0 transition-opacity ${
            versions.isPlaceholderData ? 'opacity-60' : ''
          }`}
        >
          {versions.data.versions.map((version) => {
            const here = onServer(version);
            const facts = [
              version.minecraft.length > 0 ? `Minecraft ${versionRange(version.minecraft)}` : null,
              version.loaders.length > 0 ? loaderNames(version.loaders) : null,
              shortDate(version.published) || null,
              version.size ? size(version.size) : null,
            ].filter(Boolean);

            return (
              <li key={version.id} className='border-b border-(--mci-line) bg-(--mci-raised) last:border-b-0'>
                <div className='flex flex-wrap items-center gap-x-4 gap-y-2 px-3 py-2.5'>
                  <div className='min-w-0 flex-1 basis-64'>
                    <div className='flex items-center gap-2'>
                      <span className='truncate font-medium'>{version.name}</span>
                      {here && (
                        <span className='shrink-0 rounded-sm bg-(--mci-accent-soft) px-1.5 py-px text-[11px] font-medium text-(--mci-accent)'>
                          On this server
                        </span>
                      )}
                      {CHANNEL_NAMES[version.channel] && (
                        <span className='shrink-0 rounded-sm border border-(--mci-line) px-1.5 py-px text-[11px] text-(--mci-warn)'>
                          {CHANNEL_NAMES[version.channel]}
                        </span>
                      )}
                      {!version.fits && (
                        <span className='shrink-0 rounded-sm border border-(--mci-line) px-1.5 py-px text-[11px] text-(--mci-dim)'>
                          Not for this server
                        </span>
                      )}
                    </div>
                    <div className='mci-num text-xs text-(--mci-dim)'>{facts.join(' · ')}</div>
                    {version.unavailable !== '' && (
                      <div className='mt-0.5 text-xs text-(--mci-warn)'>
                        {version.unavailable}{' '}
                        {version.manual && (
                          <a
                            href={version.manual}
                            target='_blank'
                            rel='noreferrer noopener'
                            className='whitespace-nowrap text-inherit underline'
                          >
                            Open its page{siteOf(version.manual) ? ` on ${siteOf(version.manual)}` : ''}{' '}
                            <FontAwesomeIcon icon={faArrowUpRightFromSquare} className='text-[10px]' />
                          </a>
                        )}
                      </div>
                    )}
                  </div>
                  {/* unfetchable ones get their link in the line above instead of a button that says no */}
                  {(here || version.unavailable === '') && (
                    <Button
                      size='xs'
                      variant={here ? 'default' : undefined}
                      disabled={!overview.canInstall || overview.busy || here}
                      onClick={() =>
                        install({ source: project.source, project: project.id, version: version.id, name: project.name })
                      }
                    >
                      {here ? 'Installed' : installed ? 'Switch to this' : 'Install'}
                    </Button>
                  )}
                </div>
              </li>
            );
          })}
        </ul>
      )}

      {project.source === 'spigot' && project.website && versions.data && (
        <p className='m-0 text-xs text-(--mci-dim)'>
          Only the copy that SpigotMC's index holds can be fetched from here.{' '}
          <a
            href={`${project.website}history`}
            target='_blank'
            rel='noreferrer noopener'
            className='whitespace-nowrap text-inherit underline'
          >
            Older versions are on its SpigotMC page{' '}
            <FontAwesomeIcon icon={faArrowUpRightFromSquare} className='text-[10px]' />
          </a>
        </p>
      )}

      {versions.data && versions.data.pages > 1 && (
        <div className='flex justify-center'>
          <Pagination size='sm' total={versions.data.pages} value={page} onChange={setPage} />
        </div>
      )}
    </div>
  );
}

export default function ProjectPage() { // one mod/plugin: what it is, its versions, and the install button
  const { kind, overview, install } = useContent();
  const server = useServerStore((state) => state.server);
  const params = useParams();
  const location = useLocation();
  const base = useContentPath(kind);
  const [searchParams, setSearchParams] = useSearchParams();
  const words = WORDS[kind];

  const parsed = sourceIdSchema.safeParse(params.source);
  const source = parsed.success ? overview.sources.find((entry) => entry.id === parsed.data) : undefined;
  const id = params.project ?? '';

  const page = useQuery({
    queryKey: contentKeys.project(kind, source?.id ?? 'modrinth', id),
    queryFn: () => getProject(server.uuid, kind, source!.id, id),
    enabled: source !== undefined && source.unavailable === '',
    staleTime: 5 * 60 * 1000,
    retry: false,
  });

  const list = (location.state as { list?: string } | null)?.list; // back to the list this was opened from, as it was, otherwise its catalogue
  const back = (
    <Link
      to={list ?? `${base}/browse/${params.source ?? ''}`}
      state={undefined}
      className='inline-flex items-center gap-1.5 text-sm text-(--mci-dim) no-underline hover:underline'
    >
      <FontAwesomeIcon icon={faArrowLeft} className='text-xs' />
      {list ? 'Back to the list' : source ? `${words.title} on ${source.name}` : words.title}
    </Link>
  );

  if (!source || source.unavailable !== '') {
    return (
      <div className='flex flex-col items-start gap-3'>
        {back}
        <Alert color='yellow'>{source?.unavailable || 'That catalogue is not available here.'}</Alert>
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

  const project = page.data;
  const installed = installedFile(overview.files, project);
  const sameCatalogue = installed?.source === project.source;
  const tab = searchParams.get('tab') === 'versions' ? 'versions' : 'about';
  const clientOnly = kind === 'mods' && project.side === 'client';
  const openTab = (value: string | null) => {
    const next = new URLSearchParams(searchParams);
    if (value === 'versions') next.set('tab', 'versions');
    else next.delete('tab');
    setSearchParams(next, { replace: true, state: location.state });
  };

  return (
    <div className='flex flex-col gap-4'>
      <div>{back}</div>

      <header className='flex flex-wrap items-start gap-x-4 gap-y-3'>
        <PackIcon url={project.icon} name={project.name} size={80} />
        <div className='min-w-0 flex-1 basis-48'>
          <h2 className='m-0 flex flex-wrap items-center gap-x-2 text-xl leading-tight font-semibold'>
            {project.name}
            {installed && (
              <span className='rounded-sm bg-(--mci-accent-soft) px-1.5 py-px text-[11px] font-medium text-(--mci-accent)'>
                On this server
              </span>
            )}
          </h2>
          <p className='m-0 mt-0.5 text-xs text-(--mci-dim)'>
            {project.author ? `by ${project.author} · ` : ''}
            {project.website ? (
              <a
                href={project.website}
                target='_blank'
                rel='noreferrer noopener'
                className='whitespace-nowrap text-inherit underline'
              >
                {SOURCE_NAMES[project.source]} <FontAwesomeIcon icon={faArrowUpRightFromSquare} className='text-[10px]' />
              </a>
            ) : (
              SOURCE_NAMES[project.source]
            )}
          </p>
          {project.summary && <p className='m-0 mt-1.5 text-sm text-(--mci-dim)'>{project.summary}</p>}
        </div>
        <div className='flex w-full flex-col items-stretch gap-1 sm:w-auto sm:items-end'>
          {installed?.update && sameCatalogue ? (
            <Button
              disabled={!overview.canInstall || !overview.canRemove || overview.busy}
              onClick={() =>
                install({
                  source: project.source,
                  project: project.id,
                  version: installed.update!.versionId,
                  name: project.name,
                })
              }
            >
              Update to {installed.update.version}
            </Button>
          ) : project.blocked ? (
            project.blocked.link && (
              <Button
                variant='default'
                onClick={() => {
                  window.open(project.blocked!.link!, '_blank', 'noopener,noreferrer');
                }}
              >
                Open its download page{siteOf(project.blocked.link) ? ` on ${siteOf(project.blocked.link)}` : ''}{' '}
                <FontAwesomeIcon icon={faArrowUpRightFromSquare} className='ml-1.5 text-[10px]' />
              </Button>
            )
          ) : installed ? (
            <Button variant='default' onClick={() => openTab('versions')}>
              Choose another version
            </Button>
          ) : (
            <Button
              disabled={!overview.canInstall || overview.busy}
              onClick={() => install({ source: project.source, project: project.id, version: null, name: project.name })}
            >
              Install
            </Button>
          )}
          <span className='mci-num max-w-72 truncate text-xs text-(--mci-dim)'>
            {installed
              ? `On this server: ${installed.version ?? installed.file}${installed.enabled ? '' : ', switched off'}`
              : project.blocked
                ? 'Cannot be installed from here'
                : !overview.canInstall
                ? `You are not allowed to install ${words.many} on this server.`
                : overview.platform.software
                  ? `The newest version for ${platformName(overview.platform)}`
                  : 'The newest version'}
          </span>
        </div>
      </header>

      {project.blocked && <Alert color='yellow'>{project.blocked.why}</Alert>}

      {clientOnly && (
        <Alert color='yellow'>
          {project.name} only works in a player's own game. On a server it does nothing, and it can stop the server
          from starting. Players install it themselves.
        </Alert>
      )}

      <Tabs value={tab} onChange={openTab}>
        <Tabs.List>
          <Tabs.Tab value='about'>About</Tabs.Tab>
          <Tabs.Tab value='versions'>Versions</Tabs.Tab>
        </Tabs.List>
      </Tabs>

      {tab === 'versions' ? (
        <Versions project={project} installed={installed} />
      ) : (
        <div className='grid grid-cols-1 gap-x-8 gap-y-5 lg:grid-cols-[minmax(0,1fr)_15rem]'>
          <div className='min-w-0'>
            {project.body.content.trim() === '' ? (
              <p className='m-0 text-sm text-(--mci-dim)'>Its authors wrote no description.</p>
            ) : (
              <RichText body={project.body} provider={project.source} />
            )}
          </div>

          <aside className='flex flex-col gap-4 lg:border-l lg:border-(--mci-line) lg:pl-6'>
            <dl className='m-0 grid grid-cols-2 gap-x-6 gap-y-3 lg:grid-cols-1'>
              {project.loaders.length > 0 && <Fact label='Made for'>{loaderNames(project.loaders)}</Fact>}
              {project.minecraft.length > 0 && <Fact label='Minecraft'>{versionRange(project.minecraft)}</Fact>}
              {project.downloads !== null && project.downloads > 0 && (
                <Fact label='Downloads'>{project.downloads.toLocaleString()}</Fact>
              )}
              {project.updated && <Fact label='Updated'>{shortDate(project.updated)}</Fact>}
              {project.license && <Fact label='Licence'>{project.license}</Fact>}
            </dl>
            {project.links.length > 0 && (
              <ul className='m-0 flex list-none flex-wrap gap-x-4 gap-y-1 p-0 text-sm lg:flex-col'>
                {project.links.map((link) => (
                  <li key={`${link.name}${link.url}`}>
                    <a href={link.url} target='_blank' rel='noreferrer noopener nofollow' className='text-inherit underline'>
                      {link.name}
                    </a>
                  </li>
                ))}
              </ul>
            )}
            {project.categories.length > 0 && (
              <ul className='m-0 flex list-none flex-wrap gap-1 p-0'>
                {project.categories.map((tag) => (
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
