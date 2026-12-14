import { createContext, useContext } from 'react';
import { useParams } from 'react-router';
import { useServerStore } from '@/stores/server.ts';
import type { Wanted } from '../../api/content.ts';
import type { ContentOverview, Kind, SourceId } from '../../lib/contentSchemas.ts';

export interface ContentState {
  kind: Kind;
  overview: ContentOverview;
  changed: () => Promise<void>; // after anything in the folder changes: refetch the list and nudge a running server to restart
  install: (wanted: Wanted & { name: string }) => void; // opens the "what would installing this do" dialog
}

export const ContentContext = createContext<ContentState | null>(null);

export function useContent(): ContentState {
  const state = useContext(ContentContext);
  if (!state) throw new Error('used outside the Mods or Plugins page');
  return state;
}

export function useContentPath(kind: Kind): string { // where the open server's mods/plugins page lives
  const params = useParams();
  const server = useServerStore((state) => state.server);
  return `/server/${params.id ?? server.uuidShort}/${kind}`;
}

export function projectPath(base: string, source: SourceId, project: string): string {
  return `${base}/project/${source}/${encodeURIComponent(project)}`;
}
