import { faDownload } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { Link, useLocation } from 'react-router';
import PackIcon from '../../components/PackIcon.tsx';
import { shortDate } from '../../lib/format.ts';
import { compact, loaderLabel, versionRange } from '../../lib/packs.ts';
import type { PackCard } from '../../lib/schemas.ts';
import { packPath, useModpacksPath } from './paths.ts';

export default function PackTile({ pack, installed }: { pack: PackCard; installed: boolean }) {
  const base = useModpacksPath();
  const location = useLocation();

  const facts = [
    pack.minecraft.length > 0 ? versionRange(pack.minecraft) : null,
    pack.loaders.length > 0 ? pack.loaders.map(loaderLabel).join(', ') : null,
    pack.updated ? shortDate(pack.updated) : null,
  ].filter(Boolean);

  return (
    <Link
      to={packPath(base, pack.provider, pack.id)}
      state={{ list: `${location.pathname}${location.search}` }} // back leads to this list as it is now, same search + page
      className={`flex gap-3 rounded-lg border bg-(--mci-raised) p-3 text-inherit no-underline transition-colors hover:bg-(--mci-hover) focus-visible:outline-2 focus-visible:outline-(--mci-accent) ${
        installed ? 'border-(--mci-accent)' : 'border-(--mci-line)'
      }`}
    >
      <PackIcon url={pack.icon} name={pack.name} size={64} />
      <div className='flex min-w-0 flex-1 flex-col'>
        <div className='flex items-center gap-2'>
          <span className='truncate font-medium'>{pack.name}</span>
          {installed && (
            <span className='shrink-0 rounded-sm bg-(--mci-accent-soft) px-1.5 py-px text-[11px] font-medium text-(--mci-accent)'>
              Installed
            </span>
          )}
        </div>
        {pack.author && <div className='truncate text-xs text-(--mci-dim)'>by {pack.author}</div>}
        {pack.summary && <p className='mci-clamp-2 m-0 mt-1 text-sm text-(--mci-dim)'>{pack.summary}</p>}
        <div className='mci-num mt-auto flex flex-wrap items-center gap-x-3 gap-y-0.5 pt-2 text-xs text-(--mci-dim)'>
          {pack.downloads !== null && pack.downloads > 0 && (
            <span title={`${pack.downloads.toLocaleString()} downloads`}>
              <FontAwesomeIcon icon={faDownload} className='mr-1 text-[10px]' />
              {compact(pack.downloads)}
            </span>
          )}
          {facts.map((fact) => (
            <span key={fact}>{fact}</span>
          ))}
        </div>
      </div>
    </Link>
  );
}
