import { faFile, faFolder } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import Checkbox from '@/elements/input/Checkbox.tsx';
import SegmentedControl from '@/elements/layout/SegmentedControl.tsx';
import { duration, plural, size } from '../lib/format.ts';
import { groups, KIND_LABEL, type Preset, presetOf, selectionFor, toggled, totals } from '../lib/removal.ts';
import type { ListedEntry } from '../lib/schemas.ts';

interface Props {
  entries: ListedEntry[];
  truncated: boolean; // more in the folder than listed
  trash: boolean; // removed files go to the trash, otherwise they're gone for good
  trashRetention: number | null; // trash retention in seconds
  selected: Set<string>;
  onChange: (selected: Set<string>) => void;
  readOnly: boolean; // caller can't delete files here: list shows, boxes are off
  suggestedLabel: string; // what the suggested preset is called for this kind of install
}

export default function RemovalPicker({ // every top level file/folder with its size and a box, only ticked ones get removed. the three presets above just tick boxes so what they do is always visible in the list
  entries,
  truncated,
  trash,
  trashRetention,
  selected,
  onChange,
  readOnly,
  suggestedLabel,
}: Props) {
  const grouped = groups(entries, selected);
  const sum = totals(entries, selected);
  const preset = presetOf(entries, selected);
  const replaced = entries.filter((entry) => entry.replaced);

  if (grouped.length === 0) {
    return (
      <p className='m-0 text-sm text-(--mci-dim)'>
        The server's folder is empty{replaced.length > 0 ? ' apart from files the install replaces' : ''}: there is
        nothing to remove.
      </p>
    );
  }

  return (
    <div className='flex flex-col gap-2'>
      {!readOnly && (
        <SegmentedControl
          fullWidth
          size='xs'
          className='mci-presets'
          value={preset}
          onChange={(value) => {
            if (value !== 'custom') onChange(selectionFor(entries, value as Exclude<Preset, 'custom'>));
          }}
          data={[
            { value: 'keep', label: 'Keep everything' },
            { value: 'suggested', label: suggestedLabel },
            { value: 'everything', label: 'Remove everything' },
            ...(preset === 'custom' ? [{ value: 'custom', label: 'My own choice' }] : []),
          ]}
        />
      )}

      <div className='mci-scroll max-h-[min(34vh,21rem)] rounded-md border border-(--mci-line)'>
        {grouped.map((group, index) => {
          const names = group.entries.map((entry) => entry.name);
          const all = group.ticked === group.entries.length;
          const label = KIND_LABEL[group.kind];

          return (
            <section key={group.kind} className={index > 0 ? 'border-t border-(--mci-line)' : undefined}>
              <header className='sticky top-0 z-10 flex items-center gap-3 bg-(--mantine-color-body) px-3 py-2'>
                <Checkbox
                  size='xs'
                  checked={all}
                  indeterminate={!all && group.ticked > 0}
                  disabled={readOnly}
                  onChange={(event) => onChange(toggled(selected, names, event.currentTarget.checked))}
                  aria-label={`Remove all: ${label.title}`}
                />
                <div className='min-w-0 flex-1'>
                  <div className='text-sm font-medium'>{label.title}</div>
                  <div className='text-xs text-(--mci-dim) sm:truncate'>{label.hint}</div>
                </div>
                <div className='mci-num shrink-0 text-right text-xs text-(--mci-dim)'>
                  {plural(group.entries.length, 'item')} · {size(group.size)}
                </div>
              </header>

              <ul className='m-0 list-none p-0 pb-1'>
                {group.entries.map((entry) => {
                  const ticked = selected.has(entry.name);
                  return (
                    <li key={entry.name}>
                      <label
                        className={`flex cursor-pointer items-center gap-3 py-1 pr-3 pl-9 text-sm hover:bg-(--mci-hover) ${
                          readOnly ? 'cursor-default' : ''
                        }`}
                      >
                        <Checkbox
                          size='xs'
                          checked={ticked}
                          disabled={readOnly}
                          onChange={(event) => onChange(toggled(selected, [entry.name], event.currentTarget.checked))}
                        />
                        <FontAwesomeIcon
                          icon={entry.directory ? faFolder : faFile}
                          className='w-3.5 shrink-0 text-(--mci-dim)'
                        />
                        <span
                          className={`min-w-0 flex-1 truncate font-mono text-[13px] ${
                            ticked ? 'text-(--mci-bad) line-through decoration-1' : ''
                          }`}
                          title={entry.name}
                        >
                          {entry.name}
                          {entry.directory ? '/' : ''}
                        </span>
                        <span className='mci-num shrink-0 text-xs text-(--mci-dim)'>{size(entry.size)}</span>
                      </label>
                    </li>
                  );
                })}
              </ul>
            </section>
          );
        })}
      </div>

      {truncated && (
        <p className='m-0 text-xs text-(--mci-warn)'>
          This server has more files at its top level than are listed here. The ones not listed are kept.
        </p>
      )}

      {replaced.length > 0 && (
        <p className='m-0 text-xs text-(--mci-dim)'>
          Replaced by the install itself:{' '}
          {replaced.map((entry, index) => (
            <span key={entry.name}>
              {index > 0 ? ', ' : ''}
              <span className='font-mono'>{entry.name}</span>
            </span>
          ))}
          . Everything not ticked stays as it is.
        </p>
      )}

      <p className='m-0 text-sm' role='status'>
        {sum.count === 0 ? (
          <span className='text-(--mci-dim)'>Nothing will be removed.</span>
        ) : trash ? (
          <>
            <strong className='font-medium'>
              {plural(sum.count, 'item')} ({size(sum.bytes)})
            </strong>{' '}
            will be moved to this server's trash{trashRetention ? ` and kept there for ${duration(trashRetention)}` : ''}
            . Until then you can put them back from the file manager's trash. If the disk fills up, the panel empties
            the oldest trash first.
          </>
        ) : (
          <span className='text-(--mci-bad)'>
            <strong className='font-medium'>
              {plural(sum.count, 'item')} ({size(sum.bytes)})
            </strong>{' '}
            will be deleted for good. This server has no trash, so they cannot be brought back.
          </span>
        )}
        {sum.worlds.length > 0 && (
          <span className='text-(--mci-bad)'>
            {' '}
            That includes {sum.worlds.length === 1 ? 'the world' : 'the worlds'}{' '}
            {sum.worlds.map((world, index) => (
              <span key={world}>
                {index > 0 ? ', ' : ''}
                <span className='font-mono'>{world}</span>
              </span>
            ))}
            .
          </span>
        )}
      </p>
    </div>
  );
}
