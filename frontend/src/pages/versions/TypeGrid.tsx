import { Link } from 'react-router';
import SoftwareIcon from '../../components/SoftwareIcon.tsx';
import { currentSoftware, table } from '../../lib/format.ts';
import type { Overview, SoftwareType } from '../../lib/schemas.ts';

const GROUPS: { id: string; title: string; hint: string }[] = [
  { id: 'recommended', title: 'Recommended', hint: '' },
  { id: 'established', title: 'Established', hint: 'Widely used, each with its own strengths.' },
  { id: 'experimental', title: 'Experimental', hint: 'Newer projects. Expect rough edges.' },
  { id: 'miscellaneous', title: 'More', hint: 'Forks and hybrids for particular needs.' },
  { id: 'limbos', title: 'Limbo servers', hint: 'Tiny waiting rooms for networks. They cannot run a normal world.' },
];

const CATEGORY = table<string>({
  plugins: 'Plugins',
  modded: 'Mods',
  proxy: 'Proxy',
  limbo: 'Limbo',
});

export function runs(type: SoftwareType): string { // "Plugins", "Mods and plugins", "Proxy". vanilla has no category, it runs neither
  const names = type.categories.map((category) => CATEGORY[category] ?? category);
  if (names.length === 0) return 'No mods or plugins';
  if (names.includes('Proxy')) return 'Proxy';
  if (names.includes('Mods') && names.includes('Plugins')) return 'Mods and plugins';
  return names.join(', ');
}

export default function TypeGrid({ overview, types }: { overview: Overview; types: SoftwareType[] }) { // every software type, in mcjars' groups
  const current = currentSoftware(overview.installed, overview.detected, types);
  const known = new Set(GROUPS.map((group) => group.id));
  const groups = [
    ...GROUPS,
    ...[...new Set(types.map((type) => type.group))] // groups mcjars adds later still show up under their own name
      .filter((id) => !known.has(id))
      .map((id) => ({ id, title: id.charAt(0).toUpperCase() + id.slice(1), hint: '' })),
  ];

  return (
    <div className='flex flex-col gap-6'>
      {groups.map((group) => {
        const members = types.filter((type) => type.group === group.id);
        if (members.length === 0) return null;

        return (
          <section key={group.id}>
            <div className='mb-2 flex flex-wrap items-baseline gap-x-3'>
              <h2 className='m-0 text-sm font-semibold'>{group.title}</h2>
              {group.hint && <span className='text-xs text-(--mci-dim)'>{group.hint}</span>}
            </div>
            <div className='grid grid-cols-[repeat(auto-fill,minmax(15rem,1fr))] gap-2'>
              {members.map((type) => {
                const installed = current?.loader === type.id.toLowerCase();
                return (
                  <Link
                    key={type.id}
                    to={type.id.toLowerCase()}
                    title={type.description}
                    className={`flex items-center gap-3 rounded-lg border bg-(--mci-raised) px-3 py-2.5 text-inherit no-underline transition-colors hover:bg-(--mci-hover) focus-visible:outline-2 focus-visible:outline-(--mci-accent) ${
                      installed ? 'border-(--mci-accent)' : 'border-(--mci-line)'
                    }`}
                  >
                    <SoftwareIcon url={type.icon} name={type.name} color={type.color} size={36} />
                    <div className='min-w-0 flex-1'>
                      <div className='flex items-center gap-2'>
                        <span className='truncate font-medium'>{type.name}</span>
                        {installed && (
                          <span className='shrink-0 rounded-sm bg-(--mci-accent-soft) px-1.5 py-px text-[11px] font-medium text-(--mci-accent)'>
                            Installed
                          </span>
                        )}
                        {type.deprecated && (
                          <span className='shrink-0 rounded-sm border border-(--mci-line) px-1.5 py-px text-[11px] text-(--mci-dim)'>
                            No longer updated
                          </span>
                        )}
                      </div>
                      <div className='truncate text-xs text-(--mci-dim)'>{runs(type)}</div>
                    </div>
                  </Link>
                );
              })}
            </div>
          </section>
        );
      })}
    </div>
  );
}
