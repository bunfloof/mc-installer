import { faCircleCheck, faCircleXmark, faRotateLeft, faTriangleExclamation } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { type ReactNode, useState } from 'react';
import { Link, useParams } from 'react-router';
import { useServerStore } from '@/stores/server.ts';
import { ago, plural } from '../lib/format.ts';
import type { Overview } from '../lib/schemas.ts';

function Row({ icon, tone, children }: { icon: typeof faCircleCheck; tone: string; children: ReactNode }) {
  return (
    <div className='flex items-start gap-2 border-t border-(--mci-line) px-4 py-2.5 text-sm'>
      <FontAwesomeIcon icon={icon} className={`mt-0.5 ${tone}`} />
      <div className='min-w-0 flex-1'>{children}</div>
    </div>
  );
}

function Toggle({ open, onClick, children }: { open: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type='button'
      aria-expanded={open}
      className='cursor-pointer border-0 bg-transparent p-0 text-inherit underline'
      onClick={onClick}
    >
      {children}
    </button>
  );
}

export function lastInstallSays(overview: Overview): boolean { // whether LastInstall has anything to show for this server
  const { outcome, report } = overview;
  if (!outcome) return false;
  if (!outcome.successful) return true;
  if (!report || report.plan !== outcome.plan) return false;
  return report.missing.length > 0 || report.clientMods.length > 0 || report.warnings.length > 0;
}

export default function LastInstall({ overview }: { overview: Overview }) { // rows under the "on this server now" card: a failure + what happened to the files, or notes/missing files/set aside mods. renders nothing if there's nothing to say
  const params = useParams();
  const server = useServerStore((state) => state.server);
  const [showParked, setShowParked] = useState(false);
  const outcome = overview.outcome;
  const report = overview.report;
  const home = `/server/${params.id ?? server.uuidShort}`;

  if (!outcome) return null;

  if (!outcome.successful) {
    const reason = report && report.plan === outcome.plan ? report.failure : null; // the reason is in the script's report, if it got far enough to write one

    return (
      <Row icon={outcome.restored > 0 ? faRotateLeft : faCircleXmark} tone='text-(--mci-bad)'>
        <span className='font-medium'>The install of {outcome.title} did not go through</span>{' '}
        <span className='text-(--mci-dim)'>({ago(outcome.at)}).</span>{' '}
        {outcome.restored > 0
          ? `The ${plural(outcome.restored, 'item')} that had been moved to the trash for it ${
              outcome.restored === 1 ? 'was' : 'were'
            } put back, so the server is as it was before.`
          : outcome.inTrash > 0
            ? `It had already begun changing files. The ${plural(outcome.inTrash, 'item')} it removed ${
                outcome.inTrash === 1 ? 'is' : 'are'
              } in the trash.`
            : 'The server is as it was before.'}
        {reason ? (
          <span className='mt-1 block text-(--mci-dim)'>
            <span className='text-inherit'>Why: </span>
            {reason}
          </span>
        ) : (
          <>
            {' '}
            <Link to={home} className='underline'>
              The console has the details.
            </Link>
          </>
        )}
      </Row>
    );
  }

  if (!report || report.plan !== outcome.plan) return null; // the report's a file on the server, only the one this exact install wrote counts

  const parked = report.clientMods.filter((mod) => mod.action === 'parked');
  const doubtful = report.clientMods.filter((mod) => mod.action !== 'parked');
  const required = report.missing.filter((file) => file.required !== false);

  return (
    <>
      {report.missing.length > 0 && (
        <Row icon={faTriangleExclamation} tone='text-(--mci-warn)'>
          <span className='font-medium'>
            {plural(report.missing.length, 'file')} of {outcome.title} {report.missing.length === 1 ? 'has' : 'have'} to
            be added by hand.
          </span>{' '}
          <span className='text-(--mci-dim)'>
            The installer was not allowed to download {report.missing.length === 1 ? 'it' : 'them'}.{' '}
            {required.length > 0
              ? 'The server may not start until they are there: download each one and upload it into the folder named.'
              : 'The pack marks them as optional.'}
          </span>
          <ul className='mci-scroll m-0 mt-1.5 flex max-h-56 list-none flex-col gap-1 p-0'>
            {report.missing.map((file) => (
              <li key={`${file.folder}/${file.name}`} className='flex flex-wrap items-baseline gap-x-2'>
                <span className='font-mono text-[13px] break-all'>
                  {file.folder ?? 'mods'}/{file.name}
                </span>
                <span className='text-xs text-(--mci-dim)'>{file.why}</span>
                {file.page && (
                  <a href={file.page} target='_blank' rel='noreferrer noopener' className='text-xs underline'>
                    Get it on CurseForge
                  </a>
                )}
              </li>
            ))}
          </ul>
        </Row>
      )}

      {(parked.length > 0 || doubtful.length > 0) && (
        <Row icon={faCircleCheck} tone='text-(--mci-good)'>
          {parked.length > 0 ? (
            <>
              <span className='font-medium'>
                {plural(parked.length, 'mod')} that only {parked.length === 1 ? 'works' : 'work'} in a player's own
                game {parked.length === 1 ? 'was' : 'were'} set aside
              </span>{' '}
              <span className='text-(--mci-dim)'>
                in the folder <span className='font-mono text-[13px]'>client-only-mods</span>, so the server can start.
                Nothing was deleted: move a file back into <span className='font-mono text-[13px]'>mods</span> if the
                server turns out to need it.
              </span>{' '}
            </>
          ) : (
            <span className='font-medium'>No mod had to be set aside. </span>
          )}
          <Toggle open={showParked} onClick={() => setShowParked((shown) => !shown)}>
            {showParked ? 'Hide the list' : parked.length > 0 ? 'Which ones, and why' : 'Mods the check was unsure about'}
          </Toggle>
          {showParked && (
            <ul className='mci-scroll m-0 mt-1.5 flex max-h-64 list-none flex-col gap-1 p-0'>
              {[...parked, ...doubtful].map((mod) => (
                <li key={mod.file} className='flex flex-wrap items-baseline gap-x-2'>
                  <span className='font-mono text-[13px] break-all'>{mod.file}</span>
                  <span className='text-xs text-(--mci-dim)'>{mod.why}</span>
                </li>
              ))}
            </ul>
          )}
        </Row>
      )}

      {report.warnings.length > 0 && (
        <Row icon={faCircleCheck} tone='text-(--mci-good)'>
          <span className='font-medium'>{outcome.title} was installed</span>{' '}
          <span className='text-(--mci-dim)'>
            ({ago(outcome.at)}), with {plural(report.warnings.length, 'note')}:
          </span>
          <ul className='m-0 mt-1 list-disc pl-5 text-(--mci-dim)'>
            {report.warnings.slice(0, 6).map((warning) => (
              <li key={warning}>{warning}</li>
            ))}
          </ul>
        </Row>
      )}
    </>
  );
}
