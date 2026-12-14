import { useQuery } from '@tanstack/react-query';
import { Route, Routes } from 'react-router';
import { httpErrorToHuman } from '@/api/axios.ts';
import ServerContentContainer from '@/elements/containers/ServerContentContainer.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import { useServerStore } from '@/stores/server.ts';
import { getOverview, getProviders, queryKeys } from '../../api/server.ts';
import StartProblemNotice from '../versions/StartProblemNotice.tsx';
import StartResetNotice from '../versions/StartResetNotice.tsx';
import Browse from './Browse.tsx';
import OwnPack from './OwnPack.tsx';
import PackPage from './PackPage.tsx';

export default function ModpacksPage() { // browse catalogues, look at a pack, install it, or install your own from a file, link or cf profile code
  const server = useServerStore((state) => state.server);

  const overview = useQuery({
    queryKey: queryKeys.overview(server.uuid),
    queryFn: () => getOverview(server.uuid),
  });
  const catalogue = useQuery({
    queryKey: queryKeys.providers(server.uuid),
    queryFn: () => getProviders(server.uuid),
    staleTime: 5 * 60 * 1000,
  });

  const error = overview.error ?? catalogue.error;

  return (
    <ServerContentContainer title='Modpacks'>
      <div className='mci flex flex-col gap-5'>
        {error ? (
          <Alert color='red'>{httpErrorToHuman(error)}</Alert>
        ) : !overview.data || !catalogue.data ? (
          <div className='flex justify-center py-16'>
            <Spinner />
          </div>
        ) : (
          <>
            {overview.data.startProblem && <StartProblemNotice problem={overview.data.startProblem} />}
            <StartResetNotice overview={overview.data} />
            <Routes>
              <Route index element={<Browse overview={overview.data} catalogue={catalogue.data} />} />
              <Route path='own' element={<OwnPack overview={overview.data} catalogue={catalogue.data} />} />
              <Route path=':provider' element={<Browse overview={overview.data} catalogue={catalogue.data} />} />
              <Route path=':provider/:pack' element={<PackPage overview={overview.data} catalogue={catalogue.data} />} />
            </Routes>
          </>
        )}
      </div>
    </ServerContentContainer>
  );
}
