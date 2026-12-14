import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Route, Routes } from 'react-router';
import { httpErrorToHuman } from '@/api/axios.ts';
import ServerContentContainer from '@/elements/containers/ServerContentContainer.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import { useServerStore } from '@/stores/server.ts';
import { getOverview, getSoftwareTypes, queryKeys } from '../../api/server.ts';
import type { SoftwareType } from '../../lib/schemas.ts';
import CurrentSoftware from './CurrentSoftware.tsx';
import SoftwareInstallDialog from './SoftwareInstallDialog.tsx';
import StartProblemNotice from './StartProblemNotice.tsx';
import StartResetNotice from './StartResetNotice.tsx';
import TypeGrid from './TypeGrid.tsx';
import VersionGrid from './VersionGrid.tsx';

export interface InstallTarget {
  software: SoftwareType;
  version: string;
}

export default function VersionsPage() {
  const server = useServerStore((state) => state.server);
  const [target, setTarget] = useState<InstallTarget | null>(null);

  const overview = useQuery({
    queryKey: queryKeys.overview(server.uuid),
    queryFn: () => getOverview(server.uuid),
  });
  const types = useQuery({
    queryKey: queryKeys.types(),
    queryFn: () => getSoftwareTypes(server.uuid),
    staleTime: 10 * 60 * 1000,
  });

  const error = overview.error ?? types.error;

  return (
    <ServerContentContainer title='Versions'>
      <div className='mci flex flex-col gap-5'>
        {error ? (
          <Alert color='red'>{httpErrorToHuman(error)}</Alert>
        ) : !overview.data || !types.data ? (
          <div className='flex justify-center py-16'>
            <Spinner />
          </div>
        ) : (
          <>
            {overview.data.startProblem && <StartProblemNotice problem={overview.data.startProblem} />}
            <StartResetNotice overview={overview.data} />
            <SoftwareInstallDialog target={target} onClose={() => setTarget(null)} overview={overview.data} />
            <Routes>
              <Route
                index
                element={
                  <>
                    <CurrentSoftware overview={overview.data} types={types.data} />
                    <TypeGrid overview={overview.data} types={types.data} />
                  </>
                }
              />
              <Route
                path=':software'
                element={<VersionGrid overview={overview.data} types={types.data} onInstall={setTarget} />}
              />
            </Routes>
          </>
        )}
      </div>
    </ServerContentContainer>
  );
}
