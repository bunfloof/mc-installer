import { useState } from 'react';

export default function PackIcon({ url, name, size = 56 }: { url: string | null | undefined; name: string; size?: number }) { // first letter on a plain tile for packs with no icon or one that won't load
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
        className='shrink-0 rounded-lg bg-(--mci-hover) object-cover'
        style={box}
      />
    );
  }

  return (
    <span
      aria-hidden
      className='flex shrink-0 items-center justify-center rounded-lg bg-(--mci-hover) font-semibold text-(--mci-dim)'
      style={{ ...box, fontSize: Math.round(size * 0.42) }}
    >
      {(name.trim().charAt(0) || '?').toUpperCase()}
    </span>
  );
}
