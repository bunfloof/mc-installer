import { useNavigate } from 'react-router';
import Tabs from '@/elements/layout/Tabs.tsx';
import { WORDS } from '../../lib/content.ts';
import { useContent, useContentPath } from './context.ts';

export default function PageTabs({ current }: { current: 'installed' | 'browse' }) {
  const { kind, overview } = useContent();
  const navigate = useNavigate();
  const base = useContentPath(kind);

  return (
    <Tabs
      value={current}
      onChange={(value) => {
        if (value && value !== current) navigate(value === 'browse' ? `${base}/browse` : base);
      }}
    >
      <Tabs.List>
        <Tabs.Tab value='installed'>
          On this server{overview.files.length > 0 ? ` (${overview.files.length})` : ''}
        </Tabs.Tab>
        <Tabs.Tab value='browse'>Find {WORDS[kind].many}</Tabs.Tab>
      </Tabs.List>
    </Tabs>
  );
}
