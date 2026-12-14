import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Link } from 'react-router';
import { httpErrorToHuman } from '@/api/axios.ts';
import updateDockerImage from '@/api/server/startup/updateDockerImage.ts';
import Button from '@/elements/buttons/Button.tsx';
import { useToast } from '@/providers/ToastProvider.tsx';
import { useServerStore } from '@/stores/server.ts';
import { queryKeys } from '../../api/server.ts';
import LastInstall, { lastInstallSays } from '../../components/LastInstall.tsx';
import PackIcon from '../../components/PackIcon.tsx';
import { ago, loaderName, plural, table } from '../../lib/format.ts';
import { javaChoice, PROVIDER_NAMES } from '../../lib/packs.ts';
import { type Overview, providerIdSchema } from '../../lib/schemas.ts';
import { packPath, useModpacksPath } from './paths.ts';

const OWN = table<string>({
  upload: 'From a pack file',
  link: 'From a download link',
  curseforge_profile: 'From a CurseForge profile',
});

export default function InstalledPack({ overview }: { overview: Overview }) { // the pack on the server if we installed it, plus whatever its install left to say. servers without one only show the latter (e.g. a failed attempt)
  const server = useServerStore((state) => state.server);
  const updateServer = useServerStore((state) => state.updateServer);
  const base = useModpacksPath();
  const queryClient = useQueryClient();
  const { addToast } = useToast();

  const installed = overview.installed?.kind === 'modpack' ? overview.installed : null;
  const currentJava = overview.images.find((image) => image.image === overview.currentImage)?.java ?? null;
  const wanted = installed?.java ? javaChoice(overview, installed.java) : null;
  const mismatch = // pack wants a different java than the server's set to, and there's an image for it
    wanted !== null && currentJava !== null && currentJava !== wanted.needed && wanted.image !== null && !wanted.current;

  const switchImage = useMutation({
    mutationFn: () => updateDockerImage(server.uuid, wanted!.image!.image),
    onSuccess: () => {
      updateServer({ image: wanted!.image!.image }); // the panel's own startup page shows the image from here
      addToast(`The server now runs on ${wanted!.image!.name}. It applies from the next start.`, 'success');
      queryClient.invalidateQueries({ queryKey: queryKeys.overview(server.uuid) });
    },
    onError: (error) => addToast(httpErrorToHuman(error), 'error'),
  });

  if (!installed) {
    if (!lastInstallSays(overview)) return null;
    return (
      <section className='rounded-lg border border-(--mci-line) bg-(--mci-raised) [&>div:first-child]:border-t-0'>
        <LastInstall overview={overview} />
      </section>
    );
  }

  const origin = installed.origin;
  const provider = providerIdSchema.safeParse(origin.provider);
  const name = // a shared profile is just a code to the panel, the install learns the name it has in the app
    (origin.provider === 'curseforge_profile' && installed.title) || origin.name || installed.title || 'A modpack';
  const from = provider.success ? PROVIDER_NAMES[provider.data] : (OWN[origin.provider ?? ''] ?? null);
  const facts = [
    installed.loader ? `${loaderName(installed.loader)}${installed.loaderVersion ? ` ${installed.loaderVersion}` : ''}` : null,
    installed.minecraft ? `Minecraft ${installed.minecraft}` : null,
    installed.mods ? plural(installed.mods, 'mod') : null,
    from,
  ].filter(Boolean);

  return (
    <section className='rounded-lg border border-(--mci-line) bg-(--mci-raised)'>
      <div className='flex flex-wrap items-center gap-x-4 gap-y-3 p-4'>
        <PackIcon url={origin.icon} name={name} size={48} />
        <div className='min-w-0 flex-1 basis-56'>
          <div className='text-[11px] tracking-wide text-(--mci-dim) uppercase'>On this server now</div>
          <div className='truncate text-lg leading-tight font-semibold'>
            {provider.success && origin.project ? (
              <Link to={packPath(base, provider.data, origin.project)} className='text-inherit no-underline hover:underline'>
                {name}
              </Link>
            ) : (
              name
            )}
            {/* catalogue packs have a version name, for own packs that field just repeats the file/site it came from */}
            {provider.success && origin.releaseName && origin.releaseName !== name && (
              <span className='font-normal text-(--mci-dim)'> · {origin.releaseName}</span>
            )}
          </div>
          <div className='mci-num truncate text-xs text-(--mci-dim)'>
            {facts.join(' · ')}
            {installed.installedAt ? ` · installed ${ago(installed.installedAt)}` : ''}
          </div>
        </div>
      </div>

      {mismatch && (
        <div className='flex flex-wrap items-center gap-x-4 gap-y-2 border-t border-(--mci-line) px-4 py-2.5 text-sm'>
          <span className='min-w-0 flex-1 basis-64'>
            <span className='font-medium text-(--mci-warn)'>
              This pack needs Java {wanted.needed}, and the server is set to Java {currentJava}.
            </span>{' '}
            <span className='text-(--mci-dim)'>It will most likely not start like that.</span>
          </span>
          {overview.canChangeImage ? (
            <Button size='xs' loading={switchImage.isPending} onClick={() => switchImage.mutate()}>
              Switch to {wanted.image!.java ? `Java ${wanted.image!.java}` : wanted.image!.name}
            </Button>
          ) : (
            <span className='text-xs text-(--mci-dim)'>You are not allowed to change this server's Java version.</span>
          )}
        </div>
      )}

      <LastInstall overview={overview} />
    </section>
  );
}
