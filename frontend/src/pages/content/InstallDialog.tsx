import { faArrowUpRightFromSquare, faCheck, faXmark } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { useQuery } from '@tanstack/react-query';
import { useEffect, useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import Checkbox from '@/elements/input/Checkbox.tsx';
import { Modal } from '@/elements/modals/Modal.tsx';
import { useToast } from '@/providers/ToastProvider.tsx';
import { useServerStore } from '@/stores/server.ts';
import { contentKeys, installContent, planInstall, type Wanted } from '../../api/content.ts';
import PackIcon from '../../components/PackIcon.tsx';
import { CHANNEL_NAMES, listed, SOURCE_NAMES, trashSentence, WORDS } from '../../lib/content.ts';
import type { PlanStep } from '../../lib/contentSchemas.ts';
import { plural, siteOf, size } from '../../lib/format.ts';
import { useContent } from './context.ts';

type Progress = 'waiting' | 'working' | 'done' | { failed: string };

const stepKey = (step: PlanStep) => `${step.source}:${step.project}`;

function StepLine({
  step,
  progress,
  ticked,
  onTick,
}: {
  step: PlanStep;
  progress: Progress | undefined;
  ticked?: boolean; // for deps of the requested project: whether it gets installed too
  onTick?: (ticked: boolean) => void;
}) {
  const facts = [
    step.version || null,
    step.channel !== 'release' ? CHANNEL_NAMES[step.channel] : null,
    step.size ? size(step.size) : null,
    SOURCE_NAMES[step.source],
  ].filter(Boolean);

  return (
    <li className='border-b border-(--mci-line) px-3 py-2 last:border-b-0'>
      <div className='flex items-center gap-3'>
        {progress !== undefined ? (
          <span className='flex w-5 shrink-0 justify-center'>
            {progress === 'working' ? (
              <Spinner size={16} />
            ) : progress === 'done' ? (
              <FontAwesomeIcon icon={faCheck} className='text-(--mci-good)' />
            ) : typeof progress === 'object' ? (
              <FontAwesomeIcon icon={faXmark} className='text-(--mci-bad)' />
            ) : null}
          </span>
        ) : onTick && step.action === 'install' ? (
          <Checkbox
            aria-label={`Install ${step.name} as well`}
            checked={ticked}
            onChange={(event) => onTick(event.currentTarget.checked)}
          />
        ) : null}
        <PackIcon url={step.icon} name={step.name} size={32} />
        <div className='min-w-0 flex-1'>
          <div className='truncate text-sm font-medium'>{step.name}</div>
          <div className='mci-num truncate text-xs text-(--mci-dim)'>{facts.join(' · ')}</div>
        </div>
        {step.action === 'keep' && <span className='shrink-0 text-xs text-(--mci-dim)'>Already on the server</span>}
      </div>
      {step.action === 'replace' && (
        <div className='mt-1 text-xs text-(--mci-dim)'>
          Takes the place of {step.existingVersion ? `${step.existingVersion} ` : ''}({step.existing}).
        </div>
      )}
      {step.action === 'unavailable' && (
        <div className='mt-1 text-xs text-(--mci-warn)'>
          {step.unavailable}{' '}
          {step.manual && (
            <a href={step.manual} target='_blank' rel='noreferrer noopener' className='whitespace-nowrap text-inherit underline'>
              Open its page{siteOf(step.manual) ? ` on ${siteOf(step.manual)}` : ''}{' '}
              <FontAwesomeIcon icon={faArrowUpRightFromSquare} className='text-[10px]' />
            </a>
          )}
        </div>
      )}
      {typeof progress === 'object' && <div className='mt-1 text-xs text-(--mci-bad)'>{progress.failed}</div>}
    </li>
  );
}

export default function InstallDialog({ // every install goes through here. asks the panel what it would do first (which file, what it replaces, what else it needs), shows that, and only the button actually changes the server
  wanted,
  onClose,
}: {
  wanted: (Wanted & { name: string }) | null;
  onClose: () => void;
}) {
  const { kind, overview, changed } = useContent();
  const server = useServerStore((state) => state.server);
  const { addToast } = useToast();
  const words = WORDS[kind];

  const [last, setLast] = useState<(Wanted & { name: string }) | null>(null); // keep showing it while the dialog closes
  if (wanted && wanted !== last) setLast(wanted);
  const shown = wanted ?? last;

  const [skipped, setSkipped] = useState<Set<string>>(new Set());
  const [progress, setProgress] = useState<Record<string, Progress>>({});
  const [phase, setPhase] = useState<'review' | 'running' | 'finished'>('review');

  useEffect(() => {
    if (!wanted) return;
    setSkipped(new Set());
    setProgress({});
    setPhase('review');
  }, [wanted]);

  const plan = useQuery({
    queryKey: contentKeys.plan(server.uuid, kind, {
      source: shown?.source ?? 'modrinth',
      project: shown?.project ?? '',
      version: shown?.version ?? null,
    }),
    queryFn: () => planInstall(server.uuid, kind, shown!),
    enabled: wanted !== null,
    staleTime: 0, // always fresh, depends on what's in the folder right now
    gcTime: 0,
    retry: false,
  });

  const steps = plan.data?.steps ?? [];
  const main = steps.find((step) => step.main);
  const needed = steps.filter((step) => !step.main);
  const todo = [ // deps first so the main project is never on the server without them
    ...needed.filter((step) => step.action === 'install' && !skipped.has(stepKey(step))),
    ...(main && (main.action === 'install' || main.action === 'replace') ? [main] : []),
  ];
  const warnings = steps.filter((step) => step.action !== 'keep').flatMap((step) => step.warnings);
  const replaces = todo.some((step) => step.action === 'replace');
  const allowed = overview.canInstall && (!replaces || overview.canRemove) && !overview.busy;

  const run = async () => {
    setPhase('running');
    setProgress(Object.fromEntries(todo.map((step) => [stepKey(step), 'waiting'])));
    let failed = false;
    for (const step of todo) {
      setProgress((current) => ({ ...current, [stepKey(step)]: 'working' }));
      try {
        await installContent(
          server.uuid,
          kind,
          { source: step.source, project: step.project, version: step.versionId },
          step.action === 'replace' ? step.existing : null,
        );
        setProgress((current) => ({ ...current, [stepKey(step)]: 'done' }));
      } catch (error) {
        failed = true;
        setProgress((current) => ({ ...current, [stepKey(step)]: { failed: httpErrorToHuman(error) } }));
        break; // whatever comes next needs what just failed
      }
    }
    await changed();
    if (failed) {
      setPhase('finished');
      return;
    }
    const others = todo.length - 1;
    addToast(
      main && todo.includes(main)
        ? `${main.name} ${main.action === 'replace' ? 'is now' : 'installed:'} ${main.version}${
            others > 0 ? `, with ${plural(others, `other ${words.one}`)} it needs` : ''
          }.`
        : `${plural(todo.length, words.one)} installed.`,
      'success',
    );
    onClose();
  };

  const title = main
    ? main.action === 'replace'
      ? `Change ${main.name} to ${main.version}`
      : `Install ${main.name}`
    : `Install ${shown?.name ?? ''}`;

  return (
    <Modal opened={wanted !== null} onClose={phase === 'running' ? () => {} : onClose} title={title} size='lg'>
      <div className='mci flex flex-col gap-4'>
        {plan.isError ? (
          <Alert color='red'>{httpErrorToHuman(plan.error)}</Alert>
        ) : !plan.data || !main ? (
          <div className='flex items-center justify-center gap-3 py-10 text-sm text-(--mci-dim)'>
            <Spinner size={18} /> Working out what it needs
          </div>
        ) : (
          <>
            {warnings.map((warning) => (
              <Alert key={warning.text} color='yellow'>
                {warning.text}
              </Alert>
            ))}
            {plan.data.clashes.length > 0 && (
              <Alert color='yellow'>
                Its author says it does not work together with {listed(plan.data.clashes)}, which{' '}
                {plan.data.clashes.length === 1 ? 'is' : 'are'} on this server.
              </Alert>
            )}

            <ul className='m-0 list-none rounded-lg border border-(--mci-line) p-0'>
              <StepLine step={main} progress={progress[stepKey(main)]} />
            </ul>

            {needed.length > 0 && (
              <div className='flex flex-col gap-1.5'>
                <div className='text-xs font-medium tracking-wide text-(--mci-dim) uppercase'>
                  {main.name} needs {needed.length === 1 ? 'this' : 'these'} to work
                </div>
                <ul className='mci-scroll m-0 max-h-[40vh] list-none rounded-lg border border-(--mci-line) p-0'>
                  {needed.map((step) => (
                    <StepLine
                      key={stepKey(step)}
                      step={step}
                      progress={progress[stepKey(step)]}
                      ticked={!skipped.has(stepKey(step))}
                      onTick={
                        phase === 'review'
                          ? (ticked) => {
                              const next = new Set(skipped);
                              if (ticked) next.delete(stepKey(step));
                              else next.add(stepKey(step));
                              setSkipped(next);
                            }
                          : undefined
                      }
                    />
                  ))}
                </ul>
              </div>
            )}
            {plan.data.needsElsewhere.length > 0 && (
              <p className='m-0 text-sm text-(--mci-warn)'>
                It also needs {listed(plan.data.needsElsewhere)}, which {plan.data.needsElsewhere.length === 1 ? 'is' : 'are'}{' '}
                not in the catalogues here. Its page says where to get {plan.data.needsElsewhere.length === 1 ? 'it' : 'them'}.
              </p>
            )}

            <p className={`m-0 text-sm ${replaces && !overview.trash ? 'text-(--mci-warn)' : 'text-(--mci-dim)'}`}>
              {phase === 'finished'
                ? 'What failed was not installed. Anything with a tick is on the server.'
                : main.action === 'keep'
                  ? `This version is already on the server${todo.length > 0 ? ', but something it needs is not.' : '.'}`
                  : main.action === 'unavailable'
                    ? `It cannot be installed from here. Upload the file into the server's ${words.folder} folder instead.`
                    : `${
                        todo.length === 1 ? 'The file goes' : `${todo.length} files go`
                      } into the server's ${words.folder} folder, after a check that ${
                        todo.length === 1 ? 'it is' : 'each is'
                      } exactly ${
                        main.source === 'spigot'
                          ? "the copy that SpigotMC's index holds"
                          : `what ${SOURCE_NAMES[main.source]} published`
                      }.${
                        replaces ? ` The old file makes room. ${trashSentence(overview, false)}` : ''
                      }`}
            </p>
            {!allowed && todo.length > 0 && phase === 'review' && (
              <p className='m-0 text-sm text-(--mci-warn)'>
                {overview.busy
                  ? 'The server is installing or restoring a backup right now.'
                  : replaces && overview.canInstall
                    ? 'Replacing a file needs the permission to delete files, which you do not have on this server.'
                    : `You are not allowed to install ${words.many} on this server.`}
              </p>
            )}
          </>
        )}

        <div className='flex justify-end gap-2'>
          <Button variant='default' disabled={phase === 'running'} onClick={onClose}>
            {phase === 'finished' || todo.length === 0 ? 'Close' : 'Cancel'}
          </Button>
          {phase !== 'finished' && todo.length > 0 && (
            <Button loading={phase === 'running'} disabled={!allowed} onClick={run}>
              {warnings.some((warning) => warning.kind !== 'maybe_client_only')
                ? 'Install anyway'
                : todo.length === 1
                  ? main?.action === 'replace'
                    ? 'Change version'
                    : 'Install'
                  : `Install ${todo.length} files`}
            </Button>
          )}
        </div>
      </div>
    </Modal>
  );
}
