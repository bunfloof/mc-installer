import { faChevronLeft, faChevronRight } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { useEffect, useState } from 'react';
import { Modal } from '@/elements/modals/Modal.tsx';
import type { PackPage } from '../../lib/schemas.ts';

type Picture = PackPage['gallery'][number];

function Thumb({ picture, onOpen }: { picture: Picture; onOpen: () => void }) { // removes itself if it doesn't load so the strip never shows a broken image
  const [failed, setFailed] = useState(false);
  if (failed) return null;

  return (
    <button
      type='button'
      onClick={onOpen}
      title={picture.title ?? undefined}
      aria-label={picture.title ? `Open the picture "${picture.title}"` : 'Open the picture'}
      className='h-32 shrink-0 cursor-zoom-in overflow-hidden rounded-md border border-(--mci-line) bg-(--mci-raised) p-0 focus-visible:outline-2 focus-visible:outline-(--mci-accent) sm:h-40'
    >
      <img
        src={picture.thumbnail ?? picture.url}
        alt={picture.title ?? ''}
        loading='lazy'
        decoding='async'
        referrerPolicy='no-referrer'
        onError={() => setFailed(true)}
        className='block h-full w-auto max-w-[80vw] object-cover'
      />
    </button>
  );
}

export default function Gallery({ pictures }: { pictures: Picture[] }) { // screenshot strip + a big view with arrows
  const [open, setOpen] = useState<number | null>(null);
  const count = pictures.length;

  useEffect(() => {
    if (open === null) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'ArrowLeft') setOpen((index) => (index === null ? null : (index + count - 1) % count));
      if (event.key === 'ArrowRight') setOpen((index) => (index === null ? null : (index + 1) % count));
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, count]);

  if (count === 0) return null;
  const shown = open === null ? null : pictures[open];

  return (
    <>
      <div className='mci-strip flex gap-2 pb-1'>
        {pictures.map((picture, index) => (
          <Thumb key={picture.url} picture={picture} onOpen={() => setOpen(index)} />
        ))}
      </div>

      <Modal
        opened={shown !== null}
        onClose={() => setOpen(null)}
        size='auto'
        title={shown?.title || `Picture ${(open ?? 0) + 1} of ${count}`}
      >
        {shown && (
          <div className='mci flex flex-col items-center gap-3'>
            <img
              src={shown.url}
              alt={shown.title ?? ''}
              referrerPolicy='no-referrer'
              className='block max-h-[72vh] max-w-full rounded-md object-contain'
            />
            {count > 1 && (
              <div className='mci-num flex items-center gap-4 text-sm text-(--mci-dim)'>
                <button
                  type='button'
                  aria-label='Previous picture'
                  className='cursor-pointer rounded-md border border-(--mci-line) bg-(--mci-raised) px-3 py-1.5 text-inherit hover:bg-(--mci-hover)'
                  onClick={() => setOpen(((open ?? 0) + count - 1) % count)}
                >
                  <FontAwesomeIcon icon={faChevronLeft} />
                </button>
                {(open ?? 0) + 1} / {count}
                <button
                  type='button'
                  aria-label='Next picture'
                  className='cursor-pointer rounded-md border border-(--mci-line) bg-(--mci-raised) px-3 py-1.5 text-inherit hover:bg-(--mci-hover)'
                  onClick={() => setOpen(((open ?? 0) + 1) % count)}
                >
                  <FontAwesomeIcon icon={faChevronRight} />
                </button>
              </div>
            )}
          </div>
        )}
      </Modal>
    </>
  );
}
