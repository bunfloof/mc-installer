import { useQuery, useQueryClient } from '@tanstack/react-query';
import { type ReactNode, useEffect, useMemo, useState } from 'react';
import { useNavigate } from 'react-router';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import Checkbox from '@/elements/input/Checkbox.tsx';
import Select from '@/elements/input/Select.tsx';
import { Modal } from '@/elements/modals/Modal.tsx';
import { useToast } from '@/providers/ToastProvider.tsx';
import { useServerStore } from '@/stores/server.ts';
import { getFiles, queryKeys } from '../api/server.ts';
import { removalList, selectionFor, totals } from '../lib/removal.ts';
import type { JavaChoice, ListedEntry, Overview, Started } from '../lib/schemas.ts';
import RemovalPicker from './RemovalPicker.tsx';

export interface InstallOptions {
  remove: string[];
  acceptEula: boolean;
  startOnCompletion: boolean;
  dockerImage: string | null;
  matchImage: boolean; // switch to the image with the java the pack turns out to need (java unknown)
}

interface Props {
  opened: boolean;
  onClose: () => void;
  title: string; // "Install Paper 1.21.4"
  purpose: 'software' | 'modpack';
  overview: Overview;
  java: JavaChoice | 'unknown' | null; // null while loading. 'unknown' for packs the installer has to open first, it finds out during the install
  keep?: string[]; // top level names this install reads so it can't remove them (the pack file being installed)
  ready: boolean; // the part above the file list is done (e.g. a build is picked)
  askEula: boolean; // mc servers need the eula accepted, proxies don't
  children: ReactNode | ((entries: ListedEntry[] | null) => ReactNode); // build picker etc. gets the server's files once listed so it can warn about what the install means for them
  install: (options: InstallOptions) => Promise<Started>;
}

function Section({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className='grid grid-cols-1 gap-x-4 gap-y-1 sm:grid-cols-[7.5rem_minmax(0,1fr)]'>
      <div className='pt-1 text-xs font-medium tracking-wide text-(--mci-dim) uppercase'>{label}</div>
      <div className='min-w-0'>{children}</div>
    </div>
  );
}

export default function InstallDialog({ // the one dialog every install goes through. nothing gets removed unless it's ticked in here
  opened,
  onClose,
  title,
  purpose,
  overview,
  java: javaProp,
  keep,
  ready,
  askEula,
  children,
  install,
}: Props) {
  const server = useServerStore((state) => state.server);
  const powerState = useServerStore((state) => state.state);
  const { addToast } = useToast();
  const navigate = useNavigate();
  const queryClient = useQueryClient();

  const files = useQuery({
    queryKey: queryKeys.files(server.uuid, purpose),
    queryFn: () => getFiles(server.uuid, purpose),
    enabled: opened && overview.canListFiles,
    staleTime: 0, // always the live folder, this list decides what gets removed
    gcTime: 0,
    refetchOnWindowFocus: false,
  });

  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [acceptEula, setAcceptEula] = useState(false);
  const [startAfter, setStartAfter] = useState(false);
  const [image, setImage] = useState<string | null>(null);
  const [matchImage, setMatchImage] = useState(true);
  const [understood, setUnderstood] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const mayRemove = overview.canRemove && (overview.trash || overview.permanentDeleteAllowed); // removing needs delete perms + either a trash or the admin's ok
  const java = javaProp === 'unknown' ? null : javaProp;
  const javaUnknown = javaProp === 'unknown';
  const kept = useMemo(() => new Set(keep ?? []), [keep]);
  const entries = useMemo(
    () => (files.data?.entries ?? []).filter((entry) => !kept.has(entry.name)),
    [files.data, kept],
  );

  useEffect(() => { // reset to the suggested ticks whenever the list arrives
    if (!files.data) return;
    setSelected(mayRemove ? selectionFor(entries, 'suggested') : new Set());
    setUnderstood(false);
  }, [files.data, entries, mayRemove]);

  useEffect(() => {
    if (!opened) return;
    setError(null);
    setBusy(false);
    setAcceptEula(false);
    setStartAfter(false);
    setMatchImage(true);
  }, [opened]);

  const currentJava = overview.images.find((option) => option.image === overview.currentImage)?.java ?? null; // the image with the java this needs, if the caller can change it
  useEffect(() => {
    if (!opened) return;
    if (javaUnknown) setImage(overview.currentImage);
    else if (java) setImage(overview.canChangeImage && java.image ? java.image.image : overview.currentImage);
  }, [opened, java, javaUnknown, overview.canChangeImage, overview.currentImage]);

  const chosen = overview.images.find((option) => option.image === image) ?? null;
  const chosenJava = chosen?.java ?? (image === overview.currentImage ? currentJava : null);
  const javaWrong = java !== null && chosenJava !== null && chosenJava !== java.needed;
  const switching = image !== null && image !== overview.currentImage;

  const sum = useMemo(() => totals(entries, selected), [entries, selected]);
  const permanent = sum.count > 0 && !(files.data?.trash ?? overview.trash);
  const running = powerState !== 'offline';
  const listReady = !overview.canListFiles || files.isSuccess;
  const reset = overview.startReset;
  const blocked =
    !ready ||
    (!java && !javaUnknown) ||
    !listReady ||
    busy ||
    overview.busy ||
    (permanent && !understood) ||
    (reset !== null && !reset.allowed);

  const submit = async () => {
    setBusy(true);
    setError(null);
    try {
      await install({
        remove: mayRemove ? removalList(entries, selected) : [],
        acceptEula: askEula && acceptEula,
        startOnCompletion: startAfter,
        dockerImage: switching ? image : null,
        matchImage: javaUnknown && overview.canChangeImage && matchImage && !switching,
      });
      addToast('The install has started. You can follow it in the console.', 'success');
      queryClient.invalidateQueries({ queryKey: queryKeys.overview(server.uuid) });
      onClose();
      navigate(`/server/${server.uuidShort}`);
    } catch (problem) {
      setError(httpErrorToHuman(problem));
      files.refetch(); // folder might've changed (files trashed and restored), refetch
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal opened={opened} onClose={busy ? () => {} : onClose} title={title} size='xl'>
      <div className='mci flex flex-col gap-4'>
        {error && <Alert color='red'>{error}</Alert>}
        {overview.busy && (
          <Alert color='yellow'>
            The server is installing or restoring a backup right now. You can install once that has finished.
          </Alert>
        )}

        {typeof children === 'function' ? children(files.data ? entries : null) : children}

        {reset && (
          <Section label='Start command'>
            <div className='flex flex-col gap-2 text-sm'>
              <p className='m-0'>
                This server starts with a command that was typed in by hand. What is installed here would not start with
                it, so once the install has gone through, the server is put back on the standard start command for this
                kind of server.
              </p>
              <dl className='m-0 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1'>
                <dt className='text-(--mci-dim)'>Now</dt>
                <dd className='m-0 font-mono text-[13px] break-all'>{reset.current}</dd>
                <dt className='text-(--mci-dim)'>After</dt>
                <dd className='m-0 font-mono text-[13px] break-all'>{reset.command}</dd>
              </dl>
              {reset.allowed ? (
                <p className='m-0 text-(--mci-dim)'>
                  The command it has now is kept in the server's activity, and the Startup page takes a command of your
                  own again afterwards. If the install fails, the start command stays as it is.
                </p>
              ) : (
                <Alert color='red'>
                  Your account may not change the start command of this server, so this install cannot run. Ask the
                  server's owner to install, or to give you that permission.
                </Alert>
              )}
            </div>
          </Section>
        )}

        <Section label='Java'>
          {javaUnknown ? (
            <div className='flex flex-col gap-2'>
              <p className='m-0 text-sm'>
                Which Java this pack needs shows once the installer has opened it.{' '}
                <span className='text-(--mci-dim)'>
                  The server runs on {currentJava ? `Java ${currentJava}` : 'a custom image'} now.
                </span>
              </p>
              {overview.canChangeImage && overview.images.length > 1 ? (
                <Checkbox
                  size='xs'
                  checked={matchImage}
                  onChange={(event) => setMatchImage(event.currentTarget.checked)}
                  label='Switch the server to the Java version the pack needs when it is installed'
                />
              ) : (
                <p className='m-0 text-xs text-(--mci-dim)'>
                  {overview.canChangeImage
                    ? 'This server type has only one image, so it stays on it.'
                    : "You are not allowed to change this server's Java version. The end of the install log says which one the pack needs."}
                </p>
              )}
            </div>
          ) : !java ? (
            <span className='text-sm text-(--mci-dim)'>Working out which Java this needs…</span>
          ) : (
            <div className='flex flex-col gap-2'>
              <div className='flex flex-wrap items-center gap-x-3 gap-y-2'>
                <span className='text-sm'>
                  Needs <strong className='font-medium'>Java {java.needed}</strong>.{' '}
                  {switching && chosen ? (
                    <>
                      The server switches from {currentJava ? `Java ${currentJava}` : 'its current image'} to{' '}
                      {chosen.java ? `Java ${chosen.java}` : chosen.name}.
                    </>
                  ) : javaWrong ? (
                    <span className='text-(--mci-warn)'>The server stays on Java {chosenJava}.</span>
                  ) : (
                    <span className='text-(--mci-dim)'>The server already runs on it.</span>
                  )}
                </span>
                {overview.canChangeImage && overview.images.length > 1 && (
                  <Select
                    size='xs'
                    className='w-44'
                    aria-label='Java image'
                    value={image}
                    onChange={(value) => value && setImage(value)}
                    data={overview.images.map((option) => ({ value: option.image, label: option.name }))}
                  />
                )}
              </div>
              {javaWrong && (
                <p className='m-0 text-xs text-(--mci-warn)'>
                  {java.image === null
                    ? `None of this server type's images has Java ${java.needed}. The server may not start until an administrator adds one.`
                    : overview.canChangeImage
                      ? `With Java ${chosenJava} the server will most likely not start.`
                      : `You are not allowed to change this server's Java version. With Java ${chosenJava} the server will most likely not start.`}
                </p>
              )}
            </div>
          )}
        </Section>

        <Section label='Your files'>
          {!overview.canListFiles ? (
            <p className='m-0 text-sm text-(--mci-dim)'>
              You are not allowed to see this server's files, so this install removes nothing. It adds the new files
              and replaces the ones it brings itself.
            </p>
          ) : files.isError ? (
            <Alert color='red'>
              The server's files could not be listed: {httpErrorToHuman(files.error)}{' '}
              <button type='button' className='underline' onClick={() => files.refetch()}>
                Try again
              </button>
            </Alert>
          ) : !files.data ? (
            <div className='flex items-center gap-2 text-sm text-(--mci-dim)'>
              <Spinner size={16} /> Looking at what is on the server…
            </div>
          ) : (
            <div className='flex flex-col gap-2'>
              {kept.size > 0 && (
                <p className='m-0 text-xs text-(--mci-dim)'>
                  {[...kept].join(', ')} is not in this list: the install reads the pack from it.
                </p>
              )}
              {!mayRemove && (
                <p className='m-0 text-sm text-(--mci-dim)'>
                  {overview.canRemove
                    ? 'This server has no trash, and removing files for good during an install is switched off. This install keeps everything that is on the server.'
                    : 'You are not allowed to delete files on this server, so this install keeps everything that is on it.'}
                </p>
              )}
              <RemovalPicker
                entries={entries}
                truncated={files.data.truncated}
                trash={files.data.trash}
                trashRetention={files.data.trashRetention}
                selected={selected}
                onChange={(next) => {
                  setSelected(next);
                  setUnderstood(false);
                }}
                readOnly={!mayRemove || busy}
                suggestedLabel={purpose === 'modpack' ? 'Old software and mods' : 'Old software only'}
              />
              {permanent && (
                <Checkbox
                  size='xs'
                  color='red'
                  checked={understood}
                  onChange={(event) => setUnderstood(event.currentTarget.checked)}
                  label='I understand that the ticked files are deleted for good.'
                />
              )}
            </div>
          )}
        </Section>

        <Section label='When done'>
          <div className='flex flex-col gap-2'>
            {askEula && (
              <Checkbox
                size='xs'
                checked={acceptEula}
                onChange={(event) => setAcceptEula(event.currentTarget.checked)}
                label={
                  <>
                    I accept the{' '}
                    <a href='https://aka.ms/MinecraftEULA' target='_blank' rel='noreferrer noopener' className='underline'>
                      Minecraft EULA
                    </a>{' '}
                    (writes <span className='font-mono'>eula=true</span> to eula.txt)
                  </>
                }
              />
            )}
            {overview.canStart && (
              <Checkbox
                size='xs'
                checked={startAfter}
                onChange={(event) => setStartAfter(event.currentTarget.checked)}
                label='Start the server when the install has finished'
              />
            )}
          </div>
        </Section>

        {/* sticky so it's always visible, the dialog scrolls behind it */}
        <div className='sticky bottom-0 z-20 -mx-4 -mb-4 flex flex-wrap items-center justify-end gap-2 border-t border-(--mci-line) bg-(--mantine-color-body) px-4 py-3'>
          {sum.count > 0 && (
            <span className={`mci-num mr-auto text-xs ${permanent || sum.worlds.length > 0 ? 'text-(--mci-bad)' : 'text-(--mci-dim)'}`}>
              {permanent ? 'Deletes' : 'Moves to trash'}: {sum.count === 1 ? '1 item' : `${sum.count} items`}
              {sum.worlds.length > 0 ? `, ${sum.worlds.length === 1 ? 'a world' : `${sum.worlds.length} worlds`} among them` : ''}
            </span>
          )}
          <Button variant='default' onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button color={sum.worlds.length > 0 || permanent ? 'red' : undefined} loading={busy} disabled={blocked} onClick={submit}>
            {running ? 'Stop server and install' : 'Install'}
          </Button>
        </div>
      </div>
    </Modal>
  );
}

export { Section };
