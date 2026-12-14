import { useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import { Modal } from '@/elements/modals/Modal.tsx';
import { useToast } from '@/providers/ToastProvider.tsx';
import { useServerStore } from '@/stores/server.ts';
import { removeContent } from '../../api/content.ts';
import { trashSentence, WORDS } from '../../lib/content.ts';
import type { ContentFile } from '../../lib/contentSchemas.ts';
import { plural, size } from '../../lib/format.ts';
import { useContent } from './context.ts';

export default function RemoveDialog({ files, onClose }: { files: ContentFile[] | null; onClose: () => void }) { // says which files go and where before doing anything
  const { kind, overview, changed } = useContent();
  const server = useServerStore((state) => state.server);
  const { addToast } = useToast();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [last, setLast] = useState<ContentFile[]>([]); // keep the list on screen while the dialog closes
  if (files && files !== last) setLast(files);
  const shown = files ?? last;
  const words = WORDS[kind];

  const close = () => {
    setError(null);
    onClose();
  };

  const remove = async () => {
    setBusy(true);
    setError(null);
    try {
      const removed = await removeContent(
        server.uuid,
        kind,
        shown.map((file) => file.file),
      );
      addToast(
        `${shown.length === 1 ? shown[0].name : plural(removed.removed.length, words.one)} removed${
          removed.toTrash ? ". It can be restored from the server's trash" : ''
        }.`,
        'success',
      );
      await changed();
      close();
    } catch (cause) {
      setError(httpErrorToHuman(cause));
      await changed();
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      opened={files !== null}
      onClose={busy ? () => {} : close}
      title={shown.length === 1 ? `Remove ${shown[0].name}?` : `Remove ${plural(shown.length, words.one)}?`}
    >
      <div className='mci flex flex-col gap-4'>
        {error && <Alert color='red'>{error}</Alert>}
        <ul className='mci-scroll m-0 max-h-60 list-none rounded-lg border border-(--mci-line) p-0 text-sm'>
          {shown.map((file) => (
            <li
              key={file.file}
              className='mci-num flex items-baseline justify-between gap-3 border-b border-(--mci-line) px-3 py-1.5 last:border-b-0'
            >
              <span className='min-w-0 break-all'>
                {words.folder}/{file.file}
              </span>
              <span className='shrink-0 text-xs text-(--mci-dim)'>{size(file.size)}</span>
            </li>
          ))}
        </ul>
        <p className={`m-0 text-sm ${overview.trash ? 'text-(--mci-dim)' : 'text-(--mci-warn)'}`}>
          {trashSentence(overview, shown.length > 1)} {shown.length > 1 ? 'Their' : 'Its'} settings and data stay
          where they are.
        </p>
        <div className='flex justify-end gap-2'>
          <Button variant='default' disabled={busy} onClick={close}>
            Cancel
          </Button>
          <Button color='red' loading={busy} onClick={remove}>
            Remove
          </Button>
        </div>
      </div>
    </Modal>
  );
}
