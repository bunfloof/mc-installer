import Alert from '@/elements/feedback/Alert.tsx';
import type { Overview } from '../../lib/schemas.ts';

export default function StartResetNotice({ overview }: { overview: Overview }) { // for servers that start with a script or a hand typed line: says an install resets it to the egg's own start cmd. after such an install it says what the cmd was
  const reset = overview.startReset;

  if (reset) {
    return (
      <Alert color='blue' title='This server starts with a command of its own'>
        Its start command is <span className='font-mono break-all'>{reset.current}</span>, which was typed in by hand.
        What is installed from this page would not start with it, so an install also sets the start command back to the
        standard one for this kind of server. Nothing changes until you install.
      </Alert>
    );
  }

  const before = overview.installed?.origin.startBefore;
  if (before) {
    return (
      <p className='m-0 text-xs text-(--mci-dim)'>
        The last install put this server back on its standard start command. Before that it started with{' '}
        <span className='font-mono break-all'>{before}</span>.
      </p>
    );
  }

  return null;
}
