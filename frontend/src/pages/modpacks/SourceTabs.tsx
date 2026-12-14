import { faArrowUpFromBracket } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { useNavigate, useSearchParams } from 'react-router';
import Tabs from '@/elements/layout/Tabs.tsx';
import type { ProvidersResponse } from '../../lib/schemas.ts';
import { useModpacksPath } from './paths.ts';

export default function SourceTabs({ catalogue, current }: { catalogue: ProvidersResponse; current: string }) { // the catalogues + the way in for a pack that's in none of them
  const navigate = useNavigate();
  const base = useModpacksPath();
  const [searchParams] = useSearchParams();

  const open = (value: string | null) => {
    if (!value || value === current) return;
    if (value === 'own') {
      navigate(`${base}/own`);
      return;
    }
    const kept = new URLSearchParams(); // search text carries over to the next catalogue, sort and page don't since they mean something else there
    for (const key of ['q', 'mc', 'loader']) {
      const value = searchParams.get(key);
      if (value) kept.set(key, value);
    }
    const query = kept.toString();
    navigate(`${base}/${value}${query ? `?${query}` : ''}`);
  };

  return (
    <Tabs value={current} onChange={open}>
      <Tabs.List>
        {catalogue.providers.map((provider) => (
          <Tabs.Tab key={provider.id} value={provider.id}>
            {provider.name}
          </Tabs.Tab>
        ))}
        {catalogue.ownPacks && (
          <Tabs.Tab
            value='own'
            ml={catalogue.providers.length > 0 ? 'auto' : undefined}
            leftSection={<FontAwesomeIcon icon={faArrowUpFromBracket} className='text-xs' />}
          >
            Your own pack
          </Tabs.Tab>
        )}
      </Tabs.List>
    </Tabs>
  );
}
