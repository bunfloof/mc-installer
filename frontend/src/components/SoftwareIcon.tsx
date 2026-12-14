import { useState } from 'react';

export default function SoftwareIcon({ // falls back to the first letter on a tile in its own color if the image is missing or broken
  url,
  name,
  color,
  size = 40,
}: {
  url: string | null | undefined;
  name: string;
  color?: string | null;
  size?: number;
}) {
  const [failed, setFailed] = useState(false);
  const box = { width: size, height: size };

  if (url && !failed) {
    return (
      <img
        src={url}
        alt=''
        width={size}
        height={size}
        loading='lazy'
        decoding='async'
        referrerPolicy='no-referrer'
        onError={() => setFailed(true)}
        className='shrink-0 rounded-md object-contain'
        style={box}
      />
    );
  }

  return (
    <span
      aria-hidden
      className='flex shrink-0 items-center justify-center rounded-md font-semibold text-white'
      style={{ ...box, background: color || 'var(--mci-accent)', fontSize: Math.round(size * 0.45) }}
    >
      {name.charAt(0).toUpperCase()}
    </span>
  );
}
