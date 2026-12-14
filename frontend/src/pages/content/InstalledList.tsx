import { faArrowsRotate, faMagnifyingGlass, faTrashCan } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { useQueryClient } from '@tanstack/react-query';
import { useMemo, useState } from 'react';
import { Link, useNavigate } from 'react-router';
import { httpErrorToHuman } from '@/api/axios.ts';
import ActionIcon from '@/elements/buttons/ActionIcon.tsx';
import Button from '@/elements/buttons/Button.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import Select from '@/elements/input/Select.tsx';
import Switch from '@/elements/input/Switch.tsx';
import TextInput from '@/elements/input/TextInput.tsx';
import Tooltip from '@/elements/overlays/Tooltip.tsx';
import { useToast } from '@/providers/ToastProvider.tsx';
import { useServerStore } from '@/stores/server.ts';
import { contentKeys, installContent, toggleContent } from '../../api/content.ts';
import PackIcon from '../../components/PackIcon.tsx';
import { CHANNEL_NAMES, loads, SOURCE_NAMES, WORDS } from '../../lib/content.ts';
import type { ContentFile } from '../../lib/contentSchemas.ts';
import { plural, size } from '../../lib/format.ts';
import { projectPath, useContent, useContentPath } from './context.ts';
import PageTabs from './PageTabs.tsx';
import RemoveDialog from './RemoveDialog.tsx';
import UpdateAllDialog from './UpdateAllDialog.tsx';

type Show = 'all' | 'updates' | 'problems' | 'off' | 'unknown';

const SERIOUS = ['client_only', 'wrong_loader', 'twice', 'needs']; // problems that mean the file shouldn't be on this server as is

function isSerious(file: ContentFile): boolean {
  return file.enabled && file.problems.some((problem) => SERIOUS.includes(problem.kind));
}

function Badge({ tone, children }: { tone: 'accent' | 'warn' | 'bad' | 'dim'; children: string }) {
  const look = {
    accent: 'bg-(--mci-accent-soft) text-(--mci-accent)',
    warn: 'border border-(--mci-line) text-(--mci-warn)',
    bad: 'border border-(--mci-line) text-(--mci-bad)',
    dim: 'border border-(--mci-line) text-(--mci-dim)',
  }[tone];
  return <span className={`shrink-0 rounded-sm px-1.5 py-px text-[11px] font-medium ${look}`}>{children}</span>;
}

interface RowProps {
  file: ContentFile;
  working: 'toggle' | 'update' | undefined; // what the page is doing to this file right now
  onToggle: (file: ContentFile) => void;
  onUpdate: (file: ContentFile) => void;
  onRemove: (file: ContentFile) => void;
}

function Row({ file, working, onToggle, onUpdate, onRemove }: RowProps) {
  const { kind, overview, install } = useContent();
  const base = useContentPath(kind);
  const browsable = loads(overview.platform, kind) !== false;
  const locked = overview.busy || working !== undefined;

  const facts = [
    file.version ?? (file.source ? null : 'Version not known'),
    file.file,
    size(file.size),
    file.source ? SOURCE_NAMES[file.source] : null,
  ].filter(Boolean);

  return (
    <li className='border-b border-(--mci-line) bg-(--mci-raised) last:border-b-0'>
      <div className='flex flex-wrap items-center gap-x-4 gap-y-2 px-3 py-2.5'>
        <div className={`flex min-w-0 flex-1 basis-72 items-center gap-3 ${file.enabled ? '' : 'opacity-60'}`}>
          <PackIcon url={file.icon} name={file.name} size={40} />
          <div className='min-w-0 flex-1'>
            <div className='flex items-center gap-2'>
              {file.source && file.project && browsable ? (
                <Link
                  to={projectPath(base, file.source, file.project)}
                  className='truncate font-medium text-inherit no-underline hover:underline'
                >
                  {file.name}
                </Link>
              ) : (
                <span className='truncate font-medium'>{file.name}</span>
              )}
              {!file.enabled && <Badge tone='dim'>Switched off</Badge>}
              {file.channel && CHANNEL_NAMES[file.channel] && <Badge tone='warn'>{CHANNEL_NAMES[file.channel]}</Badge>}
              {!file.source && (
                <Tooltip label={`No catalogue here knows this file, so it cannot be checked for updates.`}>
                  <span className='shrink-0 cursor-help text-[11px] text-(--mci-dim) underline decoration-dotted'>
                    Not recognised
                  </span>
                </Tooltip>
              )}
            </div>
            <div className='mci-num truncate text-xs text-(--mci-dim)' title={file.file}>
              {facts.join(' · ')}
            </div>
          </div>
        </div>

        <div className='flex items-center gap-3'>
          {file.update && (
            <Tooltip label={`${file.version ?? 'This version'} → ${file.update.version}`}>
              <Button
                size='xs'
                variant='light'
                loading={working === 'update'}
                disabled={!overview.canInstall || !overview.canRemove || (locked && working !== 'update')}
                onClick={() => onUpdate(file)}
              >
                Update
              </Button>
            </Tooltip>
          )}
          <Tooltip label={file.enabled ? `Switch ${file.name} off` : `Switch ${file.name} on`}>
            <Switch
              aria-label={`${file.name} is switched on`}
              checked={file.enabled}
              disabled={!overview.canToggle || locked}
              onChange={() => onToggle(file)}
            />
          </Tooltip>
          <Tooltip label={`Remove ${file.name}`}>
            <ActionIcon
              variant='subtle'
              color='red'
              disabled={!overview.canRemove || locked}
              onClick={() => onRemove(file)}
            >
              <FontAwesomeIcon icon={faTrashCan} />
            </ActionIcon>
          </Tooltip>
        </div>
      </div>

      {/* a disabled file's missing deps aren't our problem until it's switched on */}
      {file.enabled && file.problems.length > 0 && (
        <ul className='m-0 flex list-none flex-col gap-1 px-3 pb-2.5 pl-[4.25rem] text-xs'>
          {file.problems.map((problem) => (
            <li
              key={problem.kind}
              className={SERIOUS.includes(problem.kind) ? 'text-(--mci-warn)' : 'text-(--mci-dim)'}
            >
              {problem.text}{' '}
              {problem.kind === 'client_only' && overview.canToggle && (
                <button
                  type='button'
                  disabled={locked}
                  className='cursor-pointer border-0 bg-transparent p-0 text-[length:inherit] text-inherit underline'
                  onClick={() => onToggle(file)}
                >
                  Switch it off
                </button>
              )}
              {problem.kind === 'needs' &&
                overview.canInstall &&
                browsable &&
                problem.missing.map((missing) => (
                  <button
                    key={`${missing.source}${missing.project}`}
                    type='button'
                    disabled={locked}
                    className='mr-2 cursor-pointer border-0 bg-transparent p-0 text-[length:inherit] text-inherit underline'
                    onClick={() =>
                      install({ source: missing.source, project: missing.project, version: null, name: missing.name })
                    }
                  >
                    Install {missing.name}
                  </button>
                ))}
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}

export default function InstalledList() { // what's in the folder: every mod/plugin with its toggle, update and problems, like the modrinth/cf apps list an instance's content
  const { kind, overview, changed } = useContent();
  const server = useServerStore((state) => state.server);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const base = useContentPath(kind);
  const { addToast } = useToast();
  const words = WORDS[kind];
  const able = loads(overview.platform, kind);

  const [text, setText] = useState('');
  const [show, setShow] = useState<Show>('all');
  const [working, setWorking] = useState<Record<string, 'toggle' | 'update'>>({});
  const [removing, setRemoving] = useState<ContentFile[] | null>(null);
  const [updatingAll, setUpdatingAll] = useState(false);
  const [switchingOff, setSwitchingOff] = useState(false);
  const [refreshing, setRefreshing] = useState(false);

  const files = overview.files;
  const updates = files.filter((file) => file.update !== null);
  const troubled = files.filter(isSerious);
  const clientOnly = files.filter((file) => file.enabled && file.problems.some((problem) => problem.kind === 'client_only'));
  const off = files.filter((file) => !file.enabled);
  const unknown = files.filter((file) => file.source === null);

  const shown = useMemo(() => {
    const needle = text.trim().toLowerCase();
    const set = { all: files, updates, problems: troubled, off, unknown }[show];
    return needle === ''
      ? set
      : set.filter((file) => file.name.toLowerCase().includes(needle) || file.file.toLowerCase().includes(needle));
  }, [files, show, text]);

  const mark = (file: string, what: 'toggle' | 'update' | null) =>
    setWorking((current) => {
      const next = { ...current };
      if (what) next[file] = what;
      else delete next[file];
      return next;
    });

  const toggle = async (file: ContentFile) => {
    mark(file.file, 'toggle');
    try {
      await toggleContent(server.uuid, kind, file.file, !file.enabled);
      await changed();
    } catch (error) {
      addToast(httpErrorToHuman(error), 'error');
    } finally {
      mark(file.file, null);
    }
  };

  const update = async (file: ContentFile) => {
    if (!file.update || !file.source || !file.project) return;
    mark(file.file, 'update');
    try {
      await installContent(
        server.uuid,
        kind,
        { source: file.source, project: file.project, version: file.update.versionId },
        file.file,
      );
      addToast(`${file.name} is now ${file.update.version}.`, 'success');
    } catch (error) {
      addToast(`${file.name} was not updated. ${httpErrorToHuman(error)}`, 'error');
    } finally {
      await changed();
      mark(file.file, null);
    }
  };

  const switchOffClientOnly = async () => {
    setSwitchingOff(true);
    let failed = 0;
    for (const file of clientOnly) {
      try {
        await toggleContent(server.uuid, kind, file.file, false);
      } catch {
        failed += 1;
      }
    }
    await changed();
    setSwitchingOff(false);
    if (failed > 0) addToast(`${plural(failed, 'mod')} could not be switched off.`, 'error');
    else addToast(`${plural(clientOnly.length, 'mod')} switched off. The files are still there.`, 'success');
  };

  const refresh = () => {
    setRefreshing(true);
    queryClient
      .invalidateQueries({ queryKey: contentKeys.overview(server.uuid, kind) })
      .finally(() => setRefreshing(false));
  };

  const filters = [
    { value: 'all', label: `All (${files.length})` },
    { value: 'updates', label: `Updates (${updates.length})` },
    { value: 'problems', label: `Problems (${troubled.length})` },
    { value: 'off', label: `Switched off (${off.length})` },
    { value: 'unknown', label: `Not recognised (${unknown.length})` },
  ];

  return (
    <div className='flex flex-col gap-4'>
      <RemoveDialog files={removing} onClose={() => setRemoving(null)} />
      <UpdateAllDialog opened={updatingAll} onClose={() => setUpdatingAll(false)} files={updates} />
      {able !== false && <PageTabs current='installed' />}

      {overview.busy && (
        <Alert color='yellow'>
          The server is installing or restoring a backup right now. Its {words.many} can be changed once that has
          finished.
        </Alert>
      )}
      {overview.notes.map((note) => (
        <Alert key={note} color='yellow'>
          {note}
        </Alert>
      ))}
      {able === false && files.length > 0 && (
        <Alert color='yellow'>
          These files are in the server's {words.folder} folder, but {overview.platform.softwareName ?? 'the server'}{' '}
          does not load them. They can be removed.
        </Alert>
      )}
      {clientOnly.length > 0 && (
        <Alert color='yellow' title={`${plural(clientOnly.length, 'mod')} here only ${clientOnly.length === 1 ? 'works' : 'work'} in a player's own game`}>
          <div className='flex flex-col items-start gap-2'>
            <span>
              Shaders, minimaps, menus and the like do nothing on a server, and some stop it from starting:{' '}
              {clientOnly
                .slice(0, 6)
                .map((file) => file.name)
                .join(', ')}
              {clientOnly.length > 6 ? ` and ${clientOnly.length - 6} more` : ''}. Switching them off keeps the files, so
              each can be switched back on.
            </span>
            {overview.canToggle && (
              <Button size='xs' loading={switchingOff} disabled={overview.busy} onClick={switchOffClientOnly}>
                Switch {clientOnly.length === 1 ? 'it' : `all ${clientOnly.length}`} off
              </Button>
            )}
          </div>
        </Alert>
      )}

      {files.length === 0 ? (
        <div className='flex flex-col items-center gap-3 rounded-lg border border-dashed border-(--mci-line) px-4 py-12 text-center'>
          <p className='m-0 text-sm text-(--mci-dim)'>
            {able === false
              ? `There is nothing in the server's ${words.folder} folder.`
              : `No ${words.many} on this server yet.`}
          </p>
          {able !== false && overview.canInstall && (
            <Button onClick={() => navigate(`${base}/browse`)}>Find {words.many}</Button>
          )}
        </div>
      ) : (
        <>
          <div className='flex flex-wrap items-center gap-2'>
            <TextInput
              className='min-w-48 flex-1 basis-56'
              placeholder={`Filter the ${plural(files.length, words.one)} on this server`}
              aria-label={`Filter the ${words.many} on this server`}
              leftSection={<FontAwesomeIcon icon={faMagnifyingGlass} className='text-xs' />}
              value={text}
              onChange={(event) => setText(event.currentTarget.value)}
            />
            <Select
              className='w-48'
              aria-label='Show'
              allowDeselect={false}
              value={show}
              onChange={(value) => setShow((value as Show) ?? 'all')}
              data={filters}
            />
            <Tooltip label='Look at the folder again'>
              <ActionIcon variant='default' size='lg' loading={refreshing} onClick={refresh}>
                <FontAwesomeIcon icon={faArrowsRotate} />
              </ActionIcon>
            </Tooltip>
            {updates.length > 0 && (
              <Button
                disabled={!overview.canInstall || !overview.canRemove || overview.busy}
                onClick={() => setUpdatingAll(true)}
              >
                Update all ({updates.length})
              </Button>
            )}
          </div>

          {shown.length === 0 ? (
            <p className='m-0 py-8 text-center text-sm text-(--mci-dim)'>
              {show === 'updates' && text.trim() === ''
                ? `Every ${words.one} the catalogues know is up to date.`
                : `No ${words.one} here matches.`}
            </p>
          ) : (
            <ul className='m-0 list-none overflow-hidden rounded-lg border border-(--mci-line) p-0'>
              {shown.map((file) => (
                <Row
                  key={file.file}
                  file={file}
                  working={working[file.file]}
                  onToggle={toggle}
                  onUpdate={update}
                  onRemove={(target) => setRemoving([target])}
                />
              ))}
            </ul>
          )}

          {overview.truncated && (
            <p className='m-0 text-center text-xs text-(--mci-dim)'>
              The folder holds more files than are listed here. The rest are in the file manager.
            </p>
          )}
        </>
      )}
    </div>
  );
}
