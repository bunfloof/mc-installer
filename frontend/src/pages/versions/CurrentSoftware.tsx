import LastInstall from '../../components/LastInstall.tsx';
import SoftwareIcon from '../../components/SoftwareIcon.tsx';
import { ago, currentSoftware } from '../../lib/format.ts';
import type { Overview, SoftwareType } from '../../lib/schemas.ts';

function Fact({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className='min-w-0'>
      <dt className='text-[11px] tracking-wide text-(--mci-dim) uppercase'>{label}</dt>
      <dd className='m-0 truncate text-sm'>{children}</dd>
    </div>
  );
}

export default function CurrentSoftware({ overview, types }: { overview: Overview; types: SoftwareType[] }) {
  const current = currentSoftware(overview.installed, overview.detected, types);
  const type = current ? types.find((entry) => entry.id.toLowerCase() === current.loader) : undefined;
  const currentJava = overview.images.find((image) => image.image === overview.currentImage)?.java ?? null;

  return (
    <section className='rounded-lg border border-(--mci-line) bg-(--mci-raised)'>
      <div className='flex flex-wrap items-center gap-x-6 gap-y-3 p-4'>
        <div className='flex min-w-0 flex-1 items-center gap-3'>
          <SoftwareIcon url={type?.icon} name={current?.name ?? '?'} color={type?.color} size={44} />
          <div className='min-w-0'>
            <div className='text-[11px] tracking-wide text-(--mci-dim) uppercase'>On this server now</div>
            {current ? (
              <div className='truncate text-lg leading-tight font-semibold'>
                {current.packName ?? current.name}
                {current.minecraft && !current.packName && (
                  <span className='font-normal text-(--mci-dim)'> · Minecraft {current.minecraft}</span>
                )}
              </div>
            ) : (
              <div className='text-lg leading-tight font-semibold'>
                {overview.lookupFailed ? 'Could not be looked up right now' : 'Nothing the installer recognises'}
              </div>
            )}
            <div className='truncate text-xs text-(--mci-dim)'>
              {current?.packName
                ? `${current.name}${current.minecraft ? ` · Minecraft ${current.minecraft}` : ''}`
                : current?.source === 'installed'
                  ? `Installed from here ${ago(overview.installed?.installedAt)}`
                  : current
                    ? 'Recognised from the server jar'
                    : overview.start?.jar
                      ? `No known server software in ${overview.start.jar}. Pick one below to install it.`
                      : 'Pick server software below to install it.'}
            </div>
          </div>
        </div>

        <dl className='m-0 grid grid-cols-2 gap-x-6 gap-y-1 sm:flex sm:gap-x-8'>
          <Fact label='Java'>{currentJava ? `Java ${currentJava}` : 'Custom image'}</Fact>
          <Fact label='Starts'>
            <span className='font-mono text-[13px]'>
              {overview.start
                ? overview.start.argsFile === 'always'
                  ? 'unix_args.txt'
                  : (overview.start.jar ?? 'unix_args.txt')
                : 'unknown'}
            </span>
          </Fact>
        </dl>
      </div>

      <LastInstall overview={overview} />
    </section>
  );
}
