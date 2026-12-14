import { faArrowUpFromBracket, faFileZipper } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { useQuery } from '@tanstack/react-query';
import { type DragEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { useParams } from 'react-router';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import Checkbox from '@/elements/input/Checkbox.tsx';
import TextInput from '@/elements/input/TextInput.tsx';
import { uploadFiles } from '@/lib/files/uploadManager.ts';
import { useServerStore } from '@/stores/server.ts';
import { type UploadDestination, useUploadsStore } from '@/stores/uploads.ts';
import { getFiles, installPack, type PackSource, queryKeys } from '../../api/server.ts';
import InstallDialog, { Section } from '../../install/InstallDialog.tsx';
import { ago, size } from '../../lib/format.ts';
import { isPackArchive } from '../../lib/packs.ts';
import type { Overview, ProvidersResponse } from '../../lib/schemas.ts';
import InstalledPack from './InstalledPack.tsx';
import SourceTabs from './SourceTabs.tsx';

type Chosen =
  | { from: 'file'; name: string; size: number | null; uploaded: boolean }
  | { from: 'link'; url: string }
  | { from: 'profile'; code: string };

function Way({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className='rounded-lg border border-(--mci-line) bg-(--mci-raised) p-4'>
      <h3 className='m-0 mb-1 text-sm font-semibold'>{title}</h3>
      <div className='flex flex-col gap-3'>{children}</div>
    </section>
  );
}

function withoutEnding(name: string): string {
  return name.replace(/\.(zip|mrpack|tar\.gz|tgz|tar)$/i, '');
}

function httpsLink(text: string): URL | null {
  try {
    const url = new URL(text.trim());
    return url.protocol === 'https:' && url.hostname.includes('.') ? url : null;
  } catch {
    return null;
  }
}

function OwnPackDialog({ chosen, overview, onClose }: { chosen: Chosen | null; overview: Overview; onClose: () => void }) { // install dialog for a pack that's in no catalogue. mc/loader/java aren't known here, the installer figures it out when it opens the pack
  const server = useServerStore((state) => state.server);
  const [removeFile, setRemoveFile] = useState(false);

  useEffect(() => setRemoveFile(chosen?.from === 'file' && chosen.uploaded), [chosen]); // a file uploaded just for this is in the way afterwards, one that was already on the server is the customer's and stays unless they say so

  if (!chosen) return null;

  const link = chosen.from === 'link' ? httpsLink(chosen.url) : null;
  const title =
    chosen.from === 'file'
      ? `Install ${withoutEnding(chosen.name)}`
      : chosen.from === 'link'
        ? `Install a pack from ${link?.hostname ?? 'a link'}`
        : 'Install a CurseForge profile';
  const source: PackSource =
    chosen.from === 'file'
      ? { from: 'file', path: chosen.name, removeFile: removeFile && overview.canRemove }
      : chosen.from === 'link'
        ? { from: 'link', url: chosen.url.trim() }
        : { from: 'profile', code: chosen.code.trim() };

  return (
    <InstallDialog
      opened
      onClose={onClose}
      title={title}
      purpose='modpack'
      overview={overview}
      java='unknown'
      keep={chosen.from === 'file' ? [chosen.name] : undefined}
      ready
      askEula
      install={(options) => installPack(server.uuid, { source, ...options })}
    >
      <Section label='Pack'>
        <div className='flex flex-col gap-1.5'>
          {chosen.from === 'file' ? (
            <div className='text-sm'>
              <span className='font-mono text-[13px] break-all'>{chosen.name}</span>
              {chosen.size !== null && <span className='mci-num text-(--mci-dim)'> · {size(chosen.size)}</span>}
            </div>
          ) : chosen.from === 'link' ? (
            <div className='font-mono text-[13px] break-all'>{chosen.url.trim()}</div>
          ) : (
            <div className='text-sm'>
              Profile code <span className='font-mono text-[13px]'>{chosen.code.trim()}</span>
            </div>
          )}
          <p className='m-0 text-xs text-(--mci-dim)'>
            {chosen.from === 'profile'
              ? 'The server is built from the mods of that profile. The ones that only work in a player’s own game are set aside in a folder, not deleted.'
              : 'The installer opens the pack and works out the Minecraft version and mod loader from what is in it. Server files go on as they are. If it is a pack made for players, its mods are fetched and the ones that only work in a player’s own game are set aside in a folder, not deleted.'}
            {chosen.from === 'link' ? ' The server downloads the file itself, so the link must work without signing in.' : ''}
          </p>
          {chosen.from === 'file' && overview.canRemove && (
            <Checkbox
              size='xs'
              checked={removeFile}
              onChange={(event) => setRemoveFile(event.currentTarget.checked)}
              label={
                <>
                  Delete <span className='font-mono'>{chosen.name}</span> from the server once the pack is installed
                </>
              }
            />
          )}
        </div>
      </Section>
    </InstallDialog>
  );
}

function shareLinkCode(text: string): string | null { // code at the end of a cf app share link, if it is one
  const found = /^https?:\/\/(?:www\.)?curseforge\.com\/(?:[^/?#]+\/)*share\/([A-Za-z0-9_-]{4,64})\/?(?:[?#].*)?$/i.exec(
    text.trim(),
  );
  return found ? found[1] : null;
}

function profileCode(text: string): string | null { // bare code or the share link
  const value = text.trim();
  return shareLinkCode(value) ?? (/^[A-Za-z0-9_-]{4,64}$/.test(value) ? value : null);
}

export default function OwnPack({ overview, catalogue }: { overview: Overview; catalogue: ProvidersResponse }) { // "your own pack": a pack file, a download link or a cf profile code
  const server = useServerStore((state) => state.server);
  const params = useParams();
  const input = useRef<HTMLInputElement>(null);

  const [chosen, setChosen] = useState<Chosen | null>(null);
  const [link, setLink] = useState('');
  const [code, setCode] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);
  const [upload, setUpload] = useState<{ name: string; size: number; seen: boolean } | null>(null); // file being uploaded for an install. seen once the panel's upload list has it

  const canInstall = overview.canInstall && overview.start !== null && !overview.busy;

  const files = useQuery({
    queryKey: queryKeys.files(server.uuid, 'modpack'),
    queryFn: () => getFiles(server.uuid, 'modpack'),
    enabled: catalogue.ownPacks && overview.canListFiles,
    staleTime: 0,
    refetchOnWindowFocus: false,
  });
  const archives = (files.data?.entries ?? []).filter((entry) => !entry.directory && isPackArchive(entry.name));

  const item = useUploadsStore((state) => { // upload is the panel's own (same as the file manager, with its progress card + pause/resume), we just watch for it to finish
    if (!upload) return null;
    let found = null;
    for (const entry of state.uploads.values()) {
      if (
        entry.destination.type === 'server' &&
        entry.destination.serverUuid === server.uuid &&
        entry.destination.directory === '/' &&
        entry.filePath === upload.name
      ) {
        found = entry;
      }
    }
    return found;
  });
  const status = item?.status ?? null;

  useEffect(() => {
    if (!upload) return;
    if (status !== null && !upload.seen) {
      setUpload({ ...upload, seen: true });
      return;
    }
    if (status === 'error') {
      setProblem(`${upload.name} could not be uploaded. Try again, or upload it in the file manager and pick it below.`);
      setUpload(null);
      return;
    }
    if (status === 'completed' || (status === null && upload.seen)) { // done, or gone from the list after being on it: check it arrived whole
      const wanted = upload;
      setUpload(null);
      files.refetch().then((listed) => {
        const arrived = listed.data?.entries.find((entry) => !entry.directory && entry.name === wanted.name);
        if (arrived && arrived.size === wanted.size) {
          setChosen({ from: 'file', name: wanted.name, size: wanted.size, uploaded: true });
        } else {
          setProblem(`${wanted.name} did not arrive on the server completely. Try uploading it again.`);
        }
      });
    }
  }, [status, upload]);

  if (!catalogue.ownPacks) {
    return (
      <div className='flex flex-col gap-4'>
        <SourceTabs catalogue={catalogue} current='own' />
        <Alert color='yellow'>Installing your own packs is switched off here.</Alert>
      </div>
    );
  }

  const start = (file: File | undefined) => {
    if (!file || upload) return;
    if (!isPackArchive(file.name)) {
      setProblem(`${file.name} is not a pack file. A pack is a .zip, .mrpack or .tar.gz file.`);
      return;
    }
    setProblem(null);
    const destination: UploadDestination = {
      type: 'server',
      serverUuid: server.uuid,
      serverName: server.name,
      routeId: params.id ?? server.uuidShort,
      directory: '/',
    };
    setUpload({ name: file.name, size: file.size, seen: false });
    uploadFiles(destination, [file]).catch((error) => {
      setProblem(httpErrorToHuman(error));
      setUpload(null);
    });
  };

  const onDrop = (event: DragEvent) => {
    event.preventDefault();
    setDragging(false);
    if (canInstall) start(event.dataTransfer.files[0]);
  };

  const linkOk = httpsLink(link) !== null;
  const sharedByLink = catalogue.profileCodes ? shareLinkCode(link) : null; // cf share link in the link box = the profile behind it
  const profile = profileCode(code);
  const codeOk = profile !== null;

  return (
    <div className='flex flex-col gap-4'>
      <InstalledPack overview={overview} />
      <SourceTabs catalogue={catalogue} current='own' />
      <OwnPackDialog chosen={chosen} overview={overview} onClose={() => setChosen(null)} />

      <p className='m-0 max-w-3xl text-sm text-(--mci-dim)'>
        For a pack that is in none of the catalogues: server files its author hands out on Discord, Patreon or a
        website, a pack exported from a launcher, or your own profile from the CurseForge app. The installer opens it,
        works out which Minecraft version, mod loader and Java it needs, and sets the server up to start it.
      </p>

      {!overview.canInstall ? (
        <p className='m-0 text-sm text-(--mci-dim)'>You can look, but you are not allowed to install on this server.</p>
      ) : (
        overview.busy && (
          <Alert color='yellow'>
            The server is installing or restoring a backup right now. You can install once that has finished.
          </Alert>
        )
      )}
      {problem && (
        <Alert color='red' withCloseButton onClose={() => setProblem(null)}>
          {problem}
        </Alert>
      )}

      <Way title='A pack file'>
        {!overview.canListFiles ? (
          <p className='m-0 text-sm text-(--mci-dim)'>
            You are not allowed to see this server's files, so a pack cannot be installed from one of them.
          </p>
        ) : (
          <>
            <div
              onDragOver={(event) => {
                event.preventDefault();
                setDragging(true);
              }}
              onDragLeave={() => setDragging(false)}
              onDrop={onDrop}
              className={`flex flex-col items-center gap-2 rounded-md border border-dashed px-4 py-6 text-center transition-colors ${
                dragging ? 'border-(--mci-accent) bg-(--mci-accent-soft)' : 'border-(--mci-line)'
              }`}
            >
              {upload ? (
                <>
                  <div className='flex items-center gap-2 text-sm'>
                    <Spinner size={16} /> Uploading <span className='font-mono text-[13px] break-all'>{upload.name}</span>
                  </div>
                  <div
                    className='h-1.5 w-full max-w-sm overflow-hidden rounded-full bg-(--mci-hover)'
                    role='progressbar'
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={Math.round(item?.progress ?? 0)}
                  >
                    <div
                      className='h-full rounded-full bg-(--mci-accent) transition-[width]'
                      style={{ width: `${Math.min(100, item?.progress ?? 0)}%` }}
                    />
                  </div>
                  <div className='mci-num text-xs text-(--mci-dim)'>
                    {size(item?.uploaded ?? 0)} of {size(upload.size)}
                    {status === 'paused' ? ' · paused' : ''}. The install dialog opens when it is there.
                  </div>
                </>
              ) : (
                <>
                  <FontAwesomeIcon icon={faArrowUpFromBracket} className='text-lg text-(--mci-dim)' />
                  <div className='text-sm'>
                    Drop the pack's file here, or{' '}
                    <button
                      type='button'
                      disabled={!canInstall}
                      className='cursor-pointer border-0 bg-transparent p-0 text-inherit underline disabled:cursor-default'
                      onClick={() => input.current?.click()}
                    >
                      choose it
                    </button>
                  </div>
                  <div className='text-xs text-(--mci-dim)'>
                    A .zip, .mrpack or .tar.gz file. It is uploaded into the server's top folder and installed from
                    there.
                  </div>
                </>
              )}
              <input
                ref={input}
                type='file'
                hidden
                accept='.zip,.mrpack,.gz,.tgz,.tar'
                onChange={(event) => {
                  start(event.currentTarget.files?.[0]);
                  event.currentTarget.value = '';
                }}
              />
            </div>

            {files.isError ? (
              <p className='m-0 text-sm text-(--mci-bad)'>
                The server's files could not be listed: {httpErrorToHuman(files.error)}
              </p>
            ) : archives.length > 0 ? (
              <div>
                <div className='mb-1 text-xs text-(--mci-dim)'>Already in the server's top folder</div>
                <ul className='m-0 list-none overflow-hidden rounded-md border border-(--mci-line) p-0'>
                  {archives.map((entry) => (
                    <li
                      key={entry.name}
                      className='flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-(--mci-line) px-3 py-2 last:border-b-0'
                    >
                      <FontAwesomeIcon icon={faFileZipper} className='text-(--mci-dim)' />
                      <span className='min-w-0 flex-1 basis-48 font-mono text-[13px] break-all'>{entry.name}</span>
                      <span className='mci-num text-xs text-(--mci-dim)'>
                        {size(entry.size)} · {ago(entry.modified)}
                      </span>
                      <Button
                        size='xs'
                        variant='default'
                        disabled={!canInstall || upload !== null}
                        onClick={() => setChosen({ from: 'file', name: entry.name, size: entry.size, uploaded: false })}
                      >
                        Install
                      </Button>
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}
          </>
        )}
      </Way>

      <Way title='A download link'>
        <p className='m-0 text-sm text-(--mci-dim)'>
          A link that downloads the pack's file directly. Share links from Dropbox and Google Drive work as they are.
        </p>
        <form
          className='flex flex-wrap items-start gap-2'
          onSubmit={(event) => {
            event.preventDefault();
            if (sharedByLink) setChosen({ from: 'profile', code: sharedByLink });
            else if (linkOk) setChosen({ from: 'link', url: link });
          }}
        >
          <TextInput
            className='min-w-48 flex-1 basis-72'
            placeholder='https://'
            aria-label='Link to the pack file'
            inputMode='url'
            autoComplete='off'
            spellCheck={false}
            value={link}
            onChange={(event) => setLink(event.currentTarget.value)}
            error={link.trim() !== '' && !linkOk ? 'The link has to start with https://' : undefined}
          />
          <Button type='submit' variant='default' disabled={!canInstall || !linkOk}>
            Install
          </Button>
        </form>
      </Way>

      {catalogue.profileCodes && (
        <Way title='A CurseForge profile code'>
          <p className='m-0 text-sm text-(--mci-dim)'>
            For a pack you put together yourself in the CurseForge app: right-click the profile, choose Share and paste
            the code or the link it gives you. It stops working after a while, so use a fresh one.
          </p>
          <form
            className='flex flex-wrap items-start gap-2'
            onSubmit={(event) => {
              event.preventDefault();
              if (profile) setChosen({ from: 'profile', code: profile });
            }}
          >
            <TextInput
              className='min-w-48 flex-1 basis-72'
              placeholder='Profile code or share link'
              aria-label='CurseForge profile code or share link'
              autoComplete='off'
              spellCheck={false}
              value={code}
              onChange={(event) => setCode(event.currentTarget.value)}
              error={
                code.trim() !== '' && !codeOk ? 'Paste the code, or the share link from the CurseForge app' : undefined
              }
            />
            <Button type='submit' variant='default' disabled={!canInstall || !codeOk}>
              Install
            </Button>
          </form>
        </Way>
      )}
    </div>
  );
}
