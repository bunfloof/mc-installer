import { faCheck, faXmark } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { useEffect, useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import Checkbox from '@/elements/input/Checkbox.tsx';
import { Modal } from '@/elements/modals/Modal.tsx';
import { useToast } from '@/providers/ToastProvider.tsx';
import { useServerStore } from '@/stores/server.ts';
import { installContent } from '../../api/content.ts';
import PackIcon from '../../components/PackIcon.tsx';
import { CHANNEL_NAMES, trashSentence, WORDS } from '../../lib/content.ts';
import type { ContentFile } from '../../lib/contentSchemas.ts';
import { plural } from '../../lib/format.ts';
import { useContent } from './context.ts';

type Progress = 'waiting' | 'working' | 'done' | { failed: string };

export default function UpdateAllDialog({ // every update at once after a look at what changes, each line can be unticked
  opened,
  onClose,
  files,
}: {
  opened: boolean;
  onClose: () => void;
  files: ContentFile[];
}) {
  const { kind, overview, changed } = useContent();
  const server = useServerStore((state) => state.server);
  const { addToast } = useToast();
  const words = WORDS[kind];

  const [list, setList] = useState<ContentFile[]>([]); // snapshot of the list from when the dialog opened, updating changes the live one
  const [left, setLeft] = useState<Set<string>>(new Set());
  const [progress, setProgress] = useState<Record<string, Progress>>({});
  const [phase, setPhase] = useState<'review' | 'running' | 'finished'>('review');

  useEffect(() => {
    if (!opened) return;
    setList(files);
    setLeft(new Set());
    setProgress({});
    setPhase('review');
  }, [opened]);

  const chosen = list.filter((file) => !left.has(file.file));

  const run = async () => {
    setPhase('running');
    setProgress(Object.fromEntries(chosen.map((file) => [file.file, 'waiting'])));
    let failed = 0;
    for (const file of chosen) {
      if (!file.update || !file.source || !file.project) continue;
      setProgress((current) => ({ ...current, [file.file]: 'working' }));
      try {
        await installContent(
          server.uuid,
          kind,
          { source: file.source, project: file.project, version: file.update.versionId },
          file.file,
        );
        setProgress((current) => ({ ...current, [file.file]: 'done' }));
      } catch (error) {
        failed += 1;
        setProgress((current) => ({ ...current, [file.file]: { failed: httpErrorToHuman(error) } }));
      }
    }
    await changed();
    if (failed === 0) {
      addToast(`${plural(chosen.length, words.one)} updated.`, 'success');
      onClose();
    } else {
      setPhase('finished');
    }
  };

  return (
    <Modal
      opened={opened}
      onClose={phase === 'running' ? () => {} : onClose}
      title={`Update ${plural(list.length, words.one)}`}
      size='lg'
    >
      <div className='mci flex flex-col gap-4'>
        <ul className='mci-scroll m-0 max-h-[50vh] list-none rounded-lg border border-(--mci-line) p-0'>
          {list.map((file) => {
            const state = progress[file.file];
            return (
              <li key={file.file} className='border-b border-(--mci-line) px-3 py-2 last:border-b-0'>
                <div className='flex items-center gap-3'>
                  {phase === 'review' ? (
                    <Checkbox
                      aria-label={`Update ${file.name}`}
                      checked={!left.has(file.file)}
                      onChange={(event) => {
                        const next = new Set(left);
                        if (event.currentTarget.checked) next.delete(file.file);
                        else next.add(file.file);
                        setLeft(next);
                      }}
                    />
                  ) : (
                    <span className='flex w-5 justify-center'>
                      {state === 'working' ? (
                        <Spinner size={16} />
                      ) : state === 'done' ? (
                        <FontAwesomeIcon icon={faCheck} className='text-(--mci-good)' />
                      ) : state && typeof state === 'object' ? (
                        <FontAwesomeIcon icon={faXmark} className='text-(--mci-bad)' />
                      ) : null}
                    </span>
                  )}
                  <PackIcon url={file.icon} name={file.name} size={28} />
                  <div className='min-w-0 flex-1'>
                    <div className='truncate text-sm font-medium'>{file.name}</div>
                    <div className='mci-num truncate text-xs text-(--mci-dim)'>
                      {file.version ?? 'now'} → {file.update?.version}
                      {file.update && CHANNEL_NAMES[file.update.channel] ? ` (${CHANNEL_NAMES[file.update.channel]})` : ''}
                      {file.enabled ? '' : ' · stays switched off'}
                    </div>
                  </div>
                </div>
                {state && typeof state === 'object' && (
                  <div className='mt-1 pl-8 text-xs text-(--mci-bad)'>{state.failed}</div>
                )}
              </li>
            );
          })}
        </ul>
        <p className={`m-0 text-sm ${overview.trash ? 'text-(--mci-dim)' : 'text-(--mci-warn)'}`}>
          {phase === 'finished'
            ? 'What failed is as it was before. The rest is updated.'
            : `Each old file makes room for its new version. ${trashSentence(overview, true)}`}
        </p>
        <div className='flex justify-end gap-2'>
          <Button variant='default' disabled={phase === 'running'} onClick={onClose}>
            {phase === 'finished' ? 'Close' : 'Cancel'}
          </Button>
          {phase !== 'finished' && (
            <Button loading={phase === 'running'} disabled={chosen.length === 0} onClick={run}>
              Update {chosen.length === list.length ? 'all' : chosen.length}
            </Button>
          )}
        </div>
      </div>
    </Modal>
  );
}
