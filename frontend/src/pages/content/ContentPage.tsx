import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useCallback, useMemo, useState } from 'react';
import { Navigate, Route, Routes } from 'react-router';
import { httpErrorToHuman } from '@/api/axios.ts';
import sendPowerAction from '@/api/server/sendPowerAction.ts';
import Button from '@/elements/buttons/Button.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import ServerContentContainer from '@/elements/containers/ServerContentContainer.tsx';
import { useServerCan } from '@/plugins/usePermissions.ts';
import { useToast } from '@/providers/ToastProvider.tsx';
import { useServerStore } from '@/stores/server.ts';
import { contentKeys, getContent, type Wanted } from '../../api/content.ts';
import { loads, WORDS } from '../../lib/content.ts';
import type { Kind } from '../../lib/contentSchemas.ts';
import Browse from './Browse.tsx';
import { ContentContext, type ContentState, useContentPath } from './context.ts';
import InstallDialog from './InstallDialog.tsx';
import InstalledList from './InstalledList.tsx';
import PlatformBar from './PlatformBar.tsx';
import ProjectPage from './ProjectPage.tsx';

function RestartHint({ kind, onDone }: { kind: Kind; onDone: () => void }) { // running servers only read mods/plugins on start
  const server = useServerStore((state) => state.server);
  const power = useServerStore((state) => state.state);
  const canRestart = useServerCan('control.restart');
  const { addToast } = useToast();
  const [asking, setAsking] = useState(false);

  if (power === 'offline') return null;

  return (
    <Alert color='blue'>
      <div className='flex flex-wrap items-center justify-between gap-x-4 gap-y-2'>
        <span>
          The server is running, and it only reads its {WORDS[kind].many} when it starts. Restart it for the changes
          to count.
        </span>
        {canRestart && (
          <Button
            size='xs'
            loading={asking}
            onClick={() => {
              setAsking(true);
              sendPowerAction(server.uuid, 'restart')
                .then(() => {
                  addToast('The server is restarting.', 'success');
                  onDone();
                })
                .catch((error) => addToast(httpErrorToHuman(error), 'error'))
                .finally(() => setAsking(false));
            }}
          >
            Restart now
          </Button>
        )}
      </div>
    </Alert>
  );
}

export default function ContentPage({ kind }: { kind: Kind }) { // mods and plugins are one page with two folders. shows what the server runs first since that decides everything else: what it can load at all and which versions get offered
  const server = useServerStore((state) => state.server);
  const queryClient = useQueryClient();
  const base = useContentPath(kind);
  const [touched, setTouched] = useState(false);
  const [wanted, setWanted] = useState<(Wanted & { name: string }) | null>(null);

  const overview = useQuery({
    queryKey: contentKeys.overview(server.uuid, kind),
    queryFn: () => getContent(server.uuid, kind),
    staleTime: 30 * 1000, // files can change behind our back (file manager, the server itself)
  });

  const changed = useCallback(async () => {
    setTouched(true);
    await queryClient.invalidateQueries({ queryKey: contentKeys.overview(server.uuid, kind) });
  }, [queryClient, server.uuid, kind]);

  const state = useMemo<ContentState | null>(
    () => (overview.data ? { kind, overview: overview.data, changed, install: setWanted } : null),
    [kind, overview.data, changed],
  );

  return (
    <ServerContentContainer title={WORDS[kind].title}>
      <div className='mci flex flex-col gap-4'>
        {overview.isError && !overview.data ? (
          <Alert color='red'>{httpErrorToHuman(overview.error)}</Alert>
        ) : !state ? (
          <div className='flex justify-center py-16'>
            <Spinner />
          </div>
        ) : (
          <ContentContext.Provider value={state}>
            <PlatformBar />
            {touched && <RestartHint kind={kind} onDone={() => setTouched(false)} />}
            <Routes>
              <Route index element={<InstalledList />} />
              {loads(state.overview.platform, kind) !== false ? (
                <>
                  <Route path='browse' element={<Browse />} />
                  <Route path='browse/:source' element={<Browse />} />
                  <Route path='project/:source/:project' element={<ProjectPage />} />
                </>
              ) : (
                // nothing to browse if the server can't load it
                <Route path='*' element={<Navigate to={base} replace />} />
              )}
            </Routes>
            <InstallDialog wanted={wanted} onClose={() => setWanted(null)} />
          </ContentContext.Provider>
        )}
      </div>
    </ServerContentContainer>
  );
}
