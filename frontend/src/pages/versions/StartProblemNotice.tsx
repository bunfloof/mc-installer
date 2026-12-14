import Alert from '@/elements/feedback/Alert.tsx';
import type { StartProblem } from '../../lib/schemas.ts';

export default function StartProblemNotice({ problem }: { problem: StartProblem }) { // why nothing can be installed here and what to change
  if (problem.problem === 'not_java') {
    return (
      <Alert color='yellow' title='This server type does not run Java'>
        Its start command does not start Java, so Minecraft server software cannot be installed on it from here.
      </Alert>
    );
  }

  if (problem.problem === 'not_offered') {
    return (
      <Alert color='yellow' title='The installer is not switched on for this server type'>
        An administrator has chosen the server types the Minecraft installer is for, and this server's type is not one
        of them.
      </Alert>
    );
  }

  if (problem.problem === 'jar_name') {
    return (
      <Alert color='yellow' title='The server jar file name needs changing first'>
        {problem.variable ? (
          <>
            The start command runs the jar named by <span className='font-mono'>{problem.variable}</span>, which is set
            to <span className='font-mono'>{problem.value ? problem.value : '(nothing)'}</span>.
          </>
        ) : (
          <>
            The start command runs <span className='font-mono'>{problem.value}</span>.
          </>
        )}{' '}
        The installer needs a plain file name that ends in <span className='font-mono'>.jar</span>, without a folder in
        it, such as <span className='font-mono'>server.jar</span>. Change it on the Startup page, then come back.
      </Alert>
    );
  }

  return (
    <Alert color='yellow' title='This start command is not one the installer can set up'>
      The server starts Java in a way the installer does not recognise, so it cannot be sure the server would start
      after an install. Server types that start a jar with <span className='font-mono'>java -jar</span> work.
    </Alert>
  );
}
