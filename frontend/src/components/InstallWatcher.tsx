import { useQueryClient } from '@tanstack/react-query';
import { useRef } from 'react';
import useWebsocketEvent, { SocketEvent } from '@/plugins/websocket/useWebsocketEvent.ts';
import { useToast } from '@/providers/ToastProvider.tsx';
import { useServerStore } from '@/stores/server.ts';
import { getOverview, queryKeys } from '../api/server.ts';

export default function InstallWatcher() { // says how an install really went. one that bails before changing anything exits clean (so the panel doesn't lock the server) and the panel says "install completed", so we check our own record and tell the customer if nothing got installed
  const uuid = useServerStore((state) => state.server?.uuid);
  const { addToast } = useToast();
  const queryClient = useQueryClient();
  const told = useRef<string | null>(null);

  useWebsocketEvent(SocketEvent.INSTALL_COMPLETED, (successful) => {
    if (!uuid || successful !== 'true') return;

    window.setTimeout(() => { // the panel reads the script's report and restores files first, give it a sec
      getOverview(uuid)
        .then((overview) => {
          queryClient.setQueryData(queryKeys.overview(uuid), overview);

          const outcome = overview.outcome;
          if (!outcome || outcome.successful || told.current === outcome.plan) return;
          if (Date.now() - new Date(outcome.at).getTime() > 120_000) return;
          told.current = outcome.plan;

          const reason = overview.report && overview.report.plan === outcome.plan ? overview.report.failure : null;
          const files =
            outcome.inTrash > 0 && outcome.restored === 0
              ? 'What it had removed is in the trash.'
              : 'Your server is as it was before.';
          addToast(`${outcome.title} was not installed. ${reason ? `${reason} ` : ''}${files}`, 'error');
        })
        .catch(() => {
          // versions/modpacks pages show the same thing when opened
        });
    }, 2500);
  });

  return null;
}
