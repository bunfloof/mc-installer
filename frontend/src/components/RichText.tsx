import { Fragment, type ReactNode, useMemo, useState } from 'react';
import Markdown, { type Components } from 'react-markdown';
import rehypeRaw from 'rehype-raw';
import rehypeSanitize from 'rehype-sanitize';
import remarkGfm from 'remark-gfm';
import type { PackBody } from '../lib/schemas.ts';
import { table } from '../lib/format.ts';

// descriptions are written by strangers and never go in as raw html. markdown goes through the panel's sanitizer, html gets rebuilt from an allowlist via an inert doc

const HOSTS_WITH_ADVERTS = [ // other hosting companies whose ads fill tons of pack descriptions, links to them (and any image inside) get dropped
  'bisecthosting.com',
  'bisecthosting.net',
  'akliz.net',
  'kinetichosting.com',
  'kinetichosting.net',
  'nodecraft.com',
  'shockbyte.com',
  'apexminecrafthosting.com',
  'apexhosting.gdn',
  'mcprohosting.com',
  'sparkedhost.com',
  'sparkedhost.us',
  'pebblehost.com',
  'ggservers.com',
  'scalacube.com',
  'server.pro',
  'aternos.org',
  'cubedhost.com',
  'zap-hosting.com',
  'nitrado.net',
  'g-portal.com',
  'meloncube.net',
  'bloom.host',
  'wisehosting.com',
  'wepwawet.net',
  'creeperhost.net',
  'creeper.host',
  'elixirnode.com',
  'ember.host',
  'godlike.host',
  'gamehostbros.com',
  'oneblock.host',
  'sneakyhub.com',
  'modrinth.gg',
];

function parse(url: string | null | undefined, base?: string): URL | null {
  if (!url) return null;
  try {
    return new URL(url, base);
  } catch {
    return null;
  }
}

function isAdvert(url: URL | null): boolean {
  if (!url) return false;
  const host = url.hostname.toLowerCase();
  return HOSTS_WITH_ADVERTS.some((name) => host === name || host.endsWith(`.${name}`));
}

export function linkTarget(href: string | null | undefined, base?: string): URL | null { // where a link really goes, null if nowhere safe. cf wraps outside links as /linkout?remoteUrl=<url, encoded twice>
  let url = parse(href, base);
  if (!url) return null;
  if (/(^|\.)curseforge\.com$/.test(url.hostname) && url.pathname === '/linkout') {
    let remote = url.searchParams.get('remoteUrl') ?? '';
    try {
      remote = decodeURIComponent(remote);
    } catch {
      // already plain
    }
    url = parse(remote);
    if (!url) return null;
  }
  return url.protocol === 'https:' || url.protocol === 'http:' ? url : null;
}

function pictureSource(src: string | null | undefined, base?: string): string | null {
  const url = parse(src, base);
  return url && url.protocol === 'https:' && !isAdvert(url) ? url.href : null;
}

function youtubeLink(src: string | null | undefined): string | null {
  const url = parse(src, 'https://www.youtube.com');
  if (!url || !/(^|\.)youtube(-nocookie)?\.com$/.test(url.hostname)) return null;
  const id = /^\/embed\/([A-Za-z0-9_-]{11})$/.exec(url.pathname)?.[1];
  return id ? `https://www.youtube.com/watch?v=${id}` : null;
}

function OutsideLink({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a href={href} target='_blank' rel='noreferrer noopener nofollow ugc'>
      {children}
    </a>
  );
}

function Picture({ src, alt, width, height }: { src: string; alt?: string; width?: number; height?: number }) {
  const [failed, setFailed] = useState(false); // images that don't load (dead link, page url used as an image) get dropped instead of showing broken
  if (failed) return null;

  return (
    <img
      src={src}
      alt={alt ?? ''}
      loading='lazy'
      decoding='async'
      referrerPolicy='no-referrer'
      onError={() => setFailed(true)}
      {...(width && width <= 4000 ? { width } : {})}
      {...(height && height <= 4000 ? { height } : {})}
    />
  );
}

// html

const KEPT = new Set([ // rebuilt as themselves, everything else keeps only its text
  'p', 'br', 'hr', 'strong', 'b', 'em', 'i', 'u', 's', 'del', 'ins', 'sup', 'sub', 'span', 'div',
  'ul', 'ol', 'li', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'blockquote', 'code', 'pre',
  'table', 'thead', 'tbody', 'tr', 'th', 'td', 'details', 'summary',
]);
const DROPPED = new Set([ // vanish with everything inside
  'script', 'style', 'object', 'embed', 'form', 'input', 'button', 'select', 'textarea', 'link', 'meta',
  'svg', 'math', 'noscript', 'template', 'video', 'audio', 'source', 'track', 'canvas', 'head', 'title', 'base',
]);
const VOID = new Set(['br', 'hr']);

function alignment(element: Element): string | undefined {
  const style = (element.getAttribute('style') ?? '').toLowerCase();
  const align = /text-align\s*:\s*(center|right)/.exec(style)?.[1] ?? element.getAttribute('align')?.toLowerCase();
  if (align === 'center') return 'text-center';
  if (align === 'right') return 'text-right';
  return undefined;
}

function rebuild(node: Node, key: number, base: string, budget: { left: number }): ReactNode {
  if (budget.left <= 0) return null;
  budget.left -= 1;

  if (node.nodeType === Node.TEXT_NODE) return node.textContent;
  if (node.nodeType !== Node.ELEMENT_NODE) return null;

  const element = node as Element;
  const tag = element.tagName.toLowerCase();
  if (DROPPED.has(tag)) return null;

  const children = () => Array.from(element.childNodes).map((child, index) => rebuild(child, index, base, budget));

  if (tag === 'a') {
    const target = linkTarget(element.getAttribute('href'), base);
    if (isAdvert(target)) return null;
    return target ? (
      <OutsideLink key={key} href={target.href}>
        {children()}
      </OutsideLink>
    ) : (
      <Fragment key={key}>{children()}</Fragment>
    );
  }
  if (tag === 'img') {
    const src = pictureSource(element.getAttribute('src'), base);
    if (!src) return null;
    return (
      <Picture
        key={key}
        src={src}
        alt={element.getAttribute('alt') ?? undefined}
        width={Number(element.getAttribute('width')) || undefined}
        height={Number(element.getAttribute('height')) || undefined}
      />
    );
  }
  if (tag === 'iframe') {
    const video = youtubeLink(element.getAttribute('src'));
    return video ? ( // a link, not a player. no third party iframes in the panel
      <OutsideLink key={key} href={video}>
        Watch the video on YouTube
      </OutsideLink>
    ) : null;
  }
  if (tag === 'center') {
    return (
      <div key={key} className='text-center'>
        {children()}
      </div>
    );
  }
  if (!KEPT.has(tag)) return <Fragment key={key}>{children()}</Fragment>;

  const Tag = tag as keyof React.JSX.IntrinsicElements;
  if (VOID.has(tag)) return <Tag key={key} />;
  return (
    <Tag key={key} className={alignment(element)}>
      {children()}
    </Tag>
  );
}

const HOLDERS = 'p, div, span, center, strong, b, em, i, u, a, h1, h2, h3, h4, h5, h6, li, ul, ol, blockquote'; // wrapper elements, dropped when empty

function tidy(body: Element, base: string) { // strips what won't be shown, then whatever that leaves empty. descriptions are full of banner links and spacer paragraphs, otherwise every dropped ad leaves a hole
  for (const element of Array.from(body.querySelectorAll('a[href]'))) {
    if (isAdvert(linkTarget(element.getAttribute('href'), base))) element.remove();
  }
  for (const element of Array.from(body.querySelectorAll('img'))) {
    if (!pictureSource(element.getAttribute('src'), base)) element.remove();
  }
  for (const element of Array.from(body.querySelectorAll('iframe'))) {
    if (!youtubeLink(element.getAttribute('src'))) element.remove();
  }
  for (const tag of DROPPED) {
    for (const element of Array.from(body.getElementsByTagName(tag))) element.remove();
  }

  const holders = Array.from(body.querySelectorAll(HOLDERS)).reverse(); // inside out so a <p> that only held an empty <span> goes too
  for (const element of holders) {
    const text = (element.textContent ?? '').replace(/[\s\u00a0\u200b]/g, '');
    if (text === '' && !element.querySelector('img, iframe, hr, table')) element.remove();
  }

  for (const br of Array.from(body.querySelectorAll('br'))) { // max one empty line in a row, none at the start/end of a block
    const previous = br.previousSibling;
    const twoBefore =
      previous?.nodeName === 'BR' && (previous.previousSibling?.nodeName === 'BR' || previous.previousSibling === null);
    if (twoBefore || (br.parentElement?.firstChild === br && br.parentElement !== body)) br.remove();
  }
}

function inertBody(content: string): Element | null { // forms/images can clobber names (<input name="remove"> shadows form.remove, <img name="body"> shadows the body) so grab the body through the document's untouched methods and drop forms first
  const document = new DOMParser().parseFromString(content, 'text/html');
  const body = Document.prototype.querySelector.call(document, 'body') as Element | null;
  if (!body) return null;

  for (const form of Array.from(body.querySelectorAll('form'))) Element.prototype.remove.call(form);

  return body;
}

function Html({ content, base }: { content: string; base: string }) {
  const tree = useMemo(() => {
    try {
      const body = inertBody(content);
      if (!body) return null;
      tidy(body, base);
      const budget = { left: 20000 }; // it's a description not a program, generous but firm ceiling
      return Array.from(body.childNodes).map((child, index) => rebuild(child, index, base, budget));
    } catch {
      return null; // markup that breaks parsing just doesn't show, and takes nothing else down with it
    }
  }, [content, base]);

  if (tree === null) return <div className='text-(--mci-dim)'>This description cannot be shown here.</div>;

  return <>{tree}</>;
}

// markdown

function markdownComponents(base: string): Components {
  return {
    a: ({ href, children }) => {
      const target = linkTarget(href, base);
      if (isAdvert(target)) return null;
      return target ? <OutsideLink href={target.href}>{children}</OutsideLink> : <>{children}</>;
    },
    img: ({ src, alt, width, height }) => {
      const source = pictureSource(typeof src === 'string' ? src : null, base);
      return source ? (
        <Picture src={source} alt={alt} width={Number(width) || undefined} height={Number(height) || undefined} />
      ) : null;
    },
    input: () => null, // checkbox lists in a description are for reading, not ticking
    source: () => null, // <picture><source srcset> names an image the filter above never sees and browsers prefer it over the <img>, so keep only the <img>
    picture: ({ children }) => <>{children}</>,
  };
}

const BASES = table<string>({
  modrinth: 'https://modrinth.com',
  curseforge: 'https://www.curseforge.com',
  ftb: 'https://www.feed-the-beast.com',
  hangar: 'https://hangar.papermc.io',
  spigot: 'https://www.spigotmc.org',
});

export default function RichText({ body, provider }: { body: PackBody; provider: string }) { // a pack's description or changelog made safe to show. provider = which site relative links belong to
  const base = BASES[provider] ?? 'https://invalid.invalid';
  const components = useMemo(() => markdownComponents(base), [base]);

  if (body.content.trim() === '') return null;

  return (
    <div className='mci-prose'>
      {body.format === 'html' ? (
        <Html content={body.content} base={base} />
      ) : body.format === 'markdown' ? (
        <Markdown remarkPlugins={[remarkGfm]} rehypePlugins={[rehypeRaw, rehypeSanitize]} components={components}>
          {body.content}
        </Markdown>
      ) : (
        body.content.split(/\n{2,}/).map((paragraph) => <p key={paragraph}>{paragraph}</p>)
      )}
    </div>
  );
}
