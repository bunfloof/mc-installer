// walks the mods/plugins pages in a headless browser on the THROWAWAY panel with a real node behind it, against the live catalogues, screenshots to /shots. run it with python3 tests/browser_content.py (that makes the servers)
import { chromium } from 'playwright-core';

const BASE = process.env.PANEL ?? 'http://web:8000';
const walk = JSON.parse(process.env.WALK);
const ONLY = (process.env.ONLY ?? '').split(',').filter(Boolean);
const browser = await chromium.launch({ executablePath: '/usr/bin/chromium', args: ['--no-sandbox', '--disable-gpu'] });

const errors = [];
let pass = 0;
const fails = [];
const check = (name, ok, extra) => {
  if (ok) pass++;
  else {
    fails.push(name);
    console.log(`FAIL ${name}  ${extra === undefined ? '' : JSON.stringify(extra).slice(0, 600)}`);
  }
};
const wants = (name) => ONLY.length === 0 || ONLY.includes(name);

async function session(user, password, { viewport = { width: 1280, height: 900 }, variant = null, scheme = 'dark' } = {}) {
  const ctx = await browser.newContext({ viewport, deviceScaleFactor: viewport.width < 500 ? 2 : 1 });
  await ctx.addInitScript(
    ([v, s]) => {
      if (!sessionStorage.getItem('seeded')) {
        if (v) localStorage.setItem('theme_variant', v);
        else localStorage.removeItem('theme_variant');
        localStorage.setItem('mantine-color-scheme-value', s);
        sessionStorage.setItem('seeded', '1');
      }
    },
    [variant, scheme],
  );
  const r = await ctx.request.post(BASE + '/api/auth/login', { data: { user, password, captcha: null } });
  if (!r.ok()) throw new Error('login failed ' + r.status());
  const page = await ctx.newPage();
  page.on('pageerror', (e) => errors.push(String(e).slice(0, 300)));
  page.on('console', (m) => {
    if (m.type() === 'error' && !/Failed to load resource|ERR_|Failed to fetch resources for node|WebSocket/.test(m.text())) {
      errors.push('console: ' + m.text().slice(0, 300));
    }
  });
  return { ctx, page };
}

const settle = async (page, ms = 600) => {
  await page.waitForLoadState('networkidle').catch(() => {});
  await page.waitForTimeout(ms);
};
const go = async (page, path, wait = '.mci') => {
  await page.goto(BASE + path, { waitUntil: 'domcontentloaded' });
  await page.waitForSelector(wait, { timeout: 30000 }).catch(() => {});
  await settle(page);
};
const shot = (page, name, options = {}) => page.screenshot({ path: `/shots/content-${name}.png`, ...options });
const text = async (page, selector = '.mci') => (await page.locator(selector).first().innerText()).replace(/\s+/g, ' ');
const body = async (page) => (await page.locator('body').innerText()).replace(/\s+/g, ' ');
const dialog = (page) => page.locator('.mantine-Modal-content');
const rows = (page) => page.locator('.mci > div > ul > li, .mci ul.rounded-lg > li');
const row = (page, name) => page.locator('.mci ul.rounded-lg > li', { hasText: name }).first();
const tiles = (page) => page.locator('.mci .grid > div');
const tile = (page, name) => page.locator('.mci .grid > div', { hasText: name }).first();
const sideways = (page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
const toastSeen = async (page, words, ms = 60000) =>
  page
    .waitForFunction((w) => document.body.innerText.includes(w), words, { timeout: ms })
    .then(() => true)
    .catch(() => false);

const S = walk.servers;
const owner = await session(walk.user, walk.password);
const { page } = owner;
const api = async (uuid, kind) => {
  const r = await owner.ctx.request.get(`${BASE}/api/client/servers/${uuid}/minecraft/content/${kind}`);
  return r.json();
};
const fileOf = async (uuid, kind, name) => (await api(uuid, kind)).files.find((f) => f.name === name || f.file === name);

const mods = `/server/${S.fabric.short}/mods`;

// the list of what's on the server
if (wants('list')) {
  await go(page, mods, '.mci ul.rounded-lg > li');
  const told = await text(page);
  check('list: says what the server runs', told.includes('This server runs Fabric 1.21.1'), told.slice(0, 300));
  check('list: both tabs', told.includes('On this server') && told.includes('Find mods'), told.slice(0, 300));
  check('list: six files', (await rows(page).count()) === 6, await rows(page).count());
  const menuMods = page.locator(`a[href="/server/${S.fabric.short}/mods"]`).first();
  const menuPlugins = page.locator(`a[href="/server/${S.fabric.short}/plugins"]`).first();
  await menuPlugins.scrollIntoViewIfNeeded().catch(() => {});
  check('list: the menu has Mods and Plugins, and both can be reached', (await menuMods.isVisible().catch(() => false)) && (await menuPlugins.isVisible().catch(() => false)), [await menuMods.count(), await menuPlugins.count()]);
  await shot(page, 'menu');
  await page.evaluate(() => window.scrollTo(0, 0));
  check('list: Lithium by name with its version', (await row(page, 'Lithium').innerText()).includes(walk.lithium.old), await row(page, 'Lithium').innerText());
  check('list: ...and an Update button', (await row(page, 'Lithium').getByRole('button', { name: 'Update' }).count()) === 1);
  check('list: the update count on the button', told.includes('Update all (1)'), told.slice(0, 400));
  check("list: mods for the player's game are called out", /2 mods here only work in a player's own game/.test(told) && told.includes('Sodium') && told.includes('Mod Menu'), told.slice(0, 700));
  check('list: a switched-off mod is marked', (await row(page, 'FerriteCore').innerText()).includes('Switched off'), await row(page, 'FerriteCore').innerText());
  check('list: an unknown file is marked', (await row(page, 'my-own-mod').innerText()).includes('Not recognised'), await row(page, 'my-own-mod').innerText());
  check('list: what a mod needs is named, with a way to install it', (await row(page, 'Mod Menu').innerText()).includes('Install Text Placeholder API'), await row(page, 'Mod Menu').innerText());
  check('list: no sideways scrolling', (await sideways(page)) <= 0, await sideways(page));
  await shot(page, 'mods-list', { fullPage: true });

  await page.getByLabel('Filter the mods on this server').fill('sod'); // filter
  await page.waitForTimeout(300);
  check('list: the filter narrows', (await rows(page).count()) === 1 && (await rows(page).first().innerText()).includes('Sodium'), await rows(page).count());
  await page.getByLabel('Filter the mods on this server').fill('');
}

// toggling
if (wants('toggle')) {
  await go(page, mods, '.mci ul.rounded-lg > li');
  await row(page, 'Lithium').locator('.mantine-Switch-track').click();
  await page.waitForFunction(() => [...document.querySelectorAll('.mci ul.rounded-lg > li')].some((li) => li.innerText.includes('Lithium') && li.innerText.includes('Switched off')), null, { timeout: 20000 }).catch(() => {});
  let file = await fileOf(S.fabric.uuid, 'mods', 'Lithium');
  check('toggle: the switch switches the mod off', file?.enabled === false && file.file.endsWith('.jar.disabled'), file);
  check('toggle: a hint to restart is not shown for a stopped server', !(await text(page)).includes('Restart it for the changes'), null);
  await row(page, 'Lithium').locator('.mantine-Switch-track').click();
  await page.waitForFunction(() => [...document.querySelectorAll('.mci ul.rounded-lg > li')].some((li) => li.innerText.includes('Lithium') && !li.innerText.includes('Switched off')), null, { timeout: 20000 }).catch(() => {});
  file = await fileOf(S.fabric.uuid, 'mods', 'Lithium');
  check('toggle: ...and on again', file?.enabled === true && file.file === walk.lithium.oldFile, file);

  await page.getByRole('button', { name: 'Switch all 2 off' }).click(); // every client side mod at once
  check('toggle: switching off all client-only mods says so', await toastSeen(page, '2 mods switched off'), (await body(page)).slice(-300));
  await settle(page);
  check('toggle: ...and the warning is gone', !(await text(page)).includes("own game"), (await text(page)).slice(0, 400));
  const sodium = await fileOf(S.fabric.uuid, 'mods', 'Sodium');
  check('toggle: ...the files are kept', sodium?.enabled === false, sodium);
  await shot(page, 'mods-list-after-switching-off', { fullPage: true });
}

// updating
if (wants('update')) {
  await go(page, mods, '.mci ul.rounded-lg > li');
  await page.getByRole('button', { name: /Update all \(1\)/ }).click();
  await dialog(page).waitFor();
  await page.waitForTimeout(400);
  const told = await text(page, '.mantine-Modal-content');
  check('update: the review lists the mod with both versions', told.includes('Lithium') && told.includes(walk.lithium.old) && told.includes(walk.lithium.new), told);
  check('update: ...and says where the old file goes', /trash/i.test(told), told);
  await shot(page, 'update-all');
  await dialog(page).getByRole('button', { name: /^Update/ }).last().click();
  check('update: it reports the result', await toastSeen(page, 'updated') || await toastSeen(page, 'is now', 5000), (await body(page)).slice(-300));
  await settle(page, 1200);
  await dialog(page).getByRole('button', { name: /Close|Done/ }).first().click().catch(() => {});
  const file = await fileOf(S.fabric.uuid, 'mods', 'Lithium');
  check('update: the new version is on the server, nothing newer offered', file?.file === walk.lithium.newFile && file.update === null, file);
  await go(page, mods, '.mci ul.rounded-lg > li');
  check('update: the list shows the new version and no Update button', (await row(page, 'Lithium').innerText()).includes(walk.lithium.new) && (await row(page, 'Lithium').getByRole('button', { name: 'Update' }).count()) === 0, await row(page, 'Lithium').innerText());
}

// removing
if (wants('remove')) {
  await go(page, mods, '.mci ul.rounded-lg > li');
  await row(page, 'my-own-mod').locator('button:has(svg[data-icon="trash-can"])').click();
  await dialog(page).waitFor();
  await page.waitForTimeout(300);
  const told = await text(page, '.mantine-Modal-content');
  check('remove: the dialog names the file and says where it goes', told.includes('my-own-mod.jar') && /trash/i.test(told), told);
  await shot(page, 'remove');
  await dialog(page).getByRole('button', { name: /^Remove/ }).click();
  await page.waitForFunction(() => ![...document.querySelectorAll('.mci ul.rounded-lg > li')].some((li) => li.innerText.includes('my-own-mod')), null, { timeout: 20000 }).catch(() => {});
  check('remove: the file is gone from the server', (await fileOf(S.fabric.uuid, 'mods', 'my-own-mod.jar')) === undefined);
}

// finding and installing
if (wants('browse')) {
  await go(page, mods, '.mci');
  await page.getByRole('tab', { name: 'Find mods' }).click();
  await page.waitForSelector('.mci .grid > div', { timeout: 30000 });
  await settle(page);
  check('browse: the address is the browse view', page.url().endsWith('/mods/browse'), page.url());
  check('browse: twenty tiles', (await tiles(page).count()) === 20, await tiles(page).count());
  const told = await text(page);
  check('browse: narrowed to what the server runs, and says so', told.includes('Only for Fabric 1.21.1'), told.slice(0, 500));
  check('browse: catalogues as tabs', (await page.getByRole('tab', { name: 'Modrinth' }).count()) === 1 && (await page.getByRole('tab', { name: 'CurseForge' }).count()) === 1);
  check('browse: what is on the server already is marked', (await tile(page, 'Fabric API').innerText()).includes('On this server'), await tile(page, 'Fabric API').innerText());
  check('browse: no sideways scrolling', (await sideways(page)) <= 0, await sideways(page));
  await shot(page, 'mods-browse', { fullPage: true });

  await page.getByLabel('Search mods on Modrinth').fill('krypton'); // search by typing
  await page.waitForFunction(() => location.search.includes('q=krypton'), null, { timeout: 5000 }).catch(() => {});
  await settle(page, 900);
  check('browse: typing searches, and the address remembers it', page.url().includes('q=krypton') && (await tile(page, 'Krypton').count()) === 1, page.url());

  await tile(page, 'Krypton').getByRole('button', { name: 'Install' }).click(); // install from a tile
  await dialog(page).waitFor();
  await page.waitForFunction(() => /goes into the server/.test(document.querySelector('.mantine-Modal-content')?.innerText ?? ''), null, { timeout: 20000 }).catch(() => {});
  await page.waitForTimeout(400);
  const asked = await text(page, '.mantine-Modal-content');
  check('install: the dialog says what will happen before anything does', asked.includes('Install Krypton') && asked.includes("goes into the server's mods folder") && asked.includes('exactly what Modrinth published'), asked);
  check('install: ...nothing is on the server yet', (await fileOf(S.fabric.uuid, 'mods', 'Krypton')) === undefined);
  await shot(page, 'install-dialog');
  await dialog(page).getByRole('button', { name: 'Install', exact: true }).click();
  check('install: it reports the result', await toastSeen(page, 'Krypton installed'), (await body(page)).slice(-300));
  await settle(page);
  check('install: the mod is on the server', (await fileOf(S.fabric.uuid, 'mods', 'Krypton'))?.enabled === true);
  check('install: the tile now says so and offers no Install', (await tile(page, 'Krypton').innerText()).includes('On this server') && (await tile(page, 'Krypton').getByRole('button', { name: 'Install' }).count()) === 0, await tile(page, 'Krypton').innerText());

  await page.getByLabel('Search mods on Modrinth').fill('iris shaders'); // a client side mod
  await page.waitForFunction(() => location.search.includes('q=iris'), null, { timeout: 5000 }).catch(() => {});
  await settle(page, 900);
  const iris = tile(page, 'Iris Shaders');
  check("browse: a mod for the player's game is marked on its tile", (await iris.count()) === 1 && (await iris.innerText()).includes("For the player's game"), await text(page));
  await iris.getByRole('button', { name: 'Install' }).click();
  await dialog(page).waitFor();
  await page.waitForFunction(() => /Install anyway|cannot be installed/.test(document.querySelector('.mantine-Modal-content')?.innerText ?? ''), null, { timeout: 20000 }).catch(() => {});
  await page.waitForTimeout(400);
  const warned = await text(page, '.mantine-Modal-content');
  check('install: ...and the dialog warns before installing it', /player's own game/.test(warned) && warned.includes('Install anyway'), warned);
  await shot(page, 'install-client-only');
  await dialog(page).getByRole('button', { name: 'Cancel' }).click();
  await page.waitForTimeout(400);
  check('install: cancelling installs nothing', (await fileOf(S.fabric.uuid, 'mods', 'Iris Shaders')) === undefined);

  await page.getByLabel('Search mods on Modrinth').fill(''); // the other switch
  await settle(page, 900);
  const before = await text(page);
  await page.locator('.mci label', { hasText: 'Only for Fabric 1.21.1' }).click();
  await page.waitForFunction(() => location.search.includes('any=1'), null, { timeout: 5000 }).catch(() => {});
  await settle(page, 900);
  check('browse: the switch widens the list to everything', page.url().includes('any=1') && (await text(page)) !== before, page.url());

  await page.getByRole('tab', { name: 'CurseForge' }).click(); // another catalogue
  await page.waitForFunction(() => location.pathname.endsWith('/browse/curseforge'), null, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(150);
  check("browse: Modrinth's entries do not stay under the CurseForge tab", (await page.locator('.mci .grid a[href*="/project/modrinth/"]').count()) === 0, await page.locator('.mci .grid a[href*="/project/modrinth/"]').count());
  await page.waitForSelector('.mci .grid a[href*="/project/curseforge/"]', { timeout: 30000 }).catch(() => {});
  await settle(page);
  check('browse: CurseForge has its own list', page.url().includes('/browse/curseforge') && (await page.locator('.mci .grid a[href*="/project/curseforge/"]').count()) > 5, [page.url(), await tiles(page).count()]);
  await shot(page, 'mods-browse-curseforge');
}

// a project's page
if (wants('project')) {
  await go(page, `${mods}/browse?q=lithium`, '.mci .grid > div');
  await tile(page, 'Lithium').locator('a').first().click();
  await page.waitForSelector('.mci header h2', { timeout: 30000 });
  await settle(page);
  check('project: opened from its tile', page.url().includes(`/mods/project/modrinth/${walk.lithium.id}`), page.url());
  let told = await text(page);
  check('project: name, state and description', told.includes('Lithium') && told.includes('On this server') && told.includes('Back to the list'), told.slice(0, 400));
  check('project: facts beside the description', told.includes('MADE FOR') || told.includes('Made for'), told.slice(0, 900));
  await shot(page, 'project');
  await page.getByRole('tab', { name: 'Versions' }).click();
  await page.waitForSelector('.mci ul.rounded-lg > li', { timeout: 30000 });
  await settle(page);
  told = await text(page);
  check('project: its versions for this server, the installed one marked', told.includes('Only versions for Fabric 1.21.1') && told.includes('Installed') && told.includes('Switch to this'), told.slice(0, 900));
  await shot(page, 'project-versions');
  await page.getByText('Back to the list').click();
  await page.waitForSelector('.mci .grid > div', { timeout: 30000 });
  check('project: back returns to the search', page.url().includes('q=lithium'), page.url());

  if (walk.needy) {
    await go(page, `${mods}/project/modrinth/${walk.needy.id}`, '.mci header h2');
    await page.locator('.mci header').getByRole('button', { name: 'Install' }).click();
    await dialog(page).waitFor();
    await page.waitForFunction(() => /needs (this|these) to work/i.test(document.querySelector('.mantine-Modal-content')?.innerText ?? ''), null, { timeout: 30000 }).catch(() => {});
    await page.waitForTimeout(400);
    const asked = await text(page, '.mantine-Modal-content');
    check('needs: the dialog lists what the mod needs', /needs (this|these) to work/i.test(asked) && asked.includes(`Install ${walk.needy.files} files`), asked);
    await shot(page, 'install-with-needs');
    await dialog(page).getByRole('button', { name: `Install ${walk.needy.files} files` }).click();
    check('needs: everything is installed together', await toastSeen(page, 'it needs', 120000), (await body(page)).slice(-300));
    await settle(page);
    const file = await fileOf(S.fabric.uuid, 'mods', walk.needy.name);
    check('needs: ...and nothing is reported missing', file && !file.problems.some((p) => p.kind === 'needs'), file);
  }
}

// servers that can't load it
if (wants('cannot')) {
  await go(page, `/server/${S.fabric.short}/plugins`, '.mci section');
  let told = await text(page);
  check('fabric: the Plugins page explains', told.includes('Fabric does not load plugins') && told.includes('loads mods, not plugins'), told.slice(0, 500));
  check('fabric: ...offers the Mods page and another software', told.includes('Go to Mods') && told.includes('Change the server software'), told.slice(0, 500));
  check('fabric: ...and no way to browse plugins', !told.includes('Find plugins'), told.slice(0, 500));
  await shot(page, 'plugins-on-fabric');
  await go(page, `/server/${S.fabric.short}/plugins/browse`, '.mci section');
  check('fabric: the browse address leads back to the explanation', !page.url().includes('/browse'), page.url());
  await page.getByRole('button', { name: 'Go to Mods' }).click();
  await page.waitForFunction(() => location.pathname.endsWith('/mods'), null, { timeout: 5000 }).catch(() => {});
  check('fabric: the button leads to the Mods page', page.url().endsWith('/mods'), page.url());

  await go(page, `/server/${S.forge.short}/plugins`, '.mci section');
  told = await text(page);
  check('forge: recognised from its files, and the Plugins page explains', told.includes('Forge does not load plugins'), told.slice(0, 500));
  check('forge: the plugin a customer put there is listed as doing nothing', told.includes('EssentialsX') && told.includes('does not load them'), told.slice(0, 900));
  check('forge: ...and can be removed', (await row(page, 'EssentialsX').locator('button:has(svg[data-icon="trash-can"])').isEnabled()), null);
  await shot(page, 'plugins-on-forge', { fullPage: true });

  await go(page, `/server/${S.paper.short}/mods`, '.mci section');
  told = await text(page);
  check('paper: the Mods page explains', told.includes('Paper does not load mods') && told.includes('Go to Plugins'), told.slice(0, 500));
  await shot(page, 'mods-on-paper');
}

// plugins
if (wants('plugins')) {
  const plugins = `/server/${S.paper.short}/plugins`;
  await go(page, plugins, '.mci ul.rounded-lg > li');
  let told = await text(page);
  check('plugins: says what the server runs', told.includes('This server runs Paper 1.21.4'), told.slice(0, 300));
  check('plugins: LuckPerms is listed', (await row(page, 'LuckPerms').count()) === 1, told.slice(0, 600));
  if (walk.hangar) {
    const line = await row(page, walk.hangar.name).innerText();
    check('plugins: the Hangar plugin is known, with an update', line.includes('Hangar') && line.includes('Update'), line);
  }
  await shot(page, 'plugins-list', { fullPage: true });

  await page.getByRole('tab', { name: 'Find plugins' }).click();
  await page.waitForSelector('.mci .grid > div', { timeout: 30000 });
  await settle(page);
  check('plugins: four catalogues', (await page.getByRole('tab', { name: 'Hangar' }).count()) === 1 && (await page.getByRole('tab', { name: 'Modrinth' }).count()) === 1 && (await page.getByRole('tab', { name: 'SpigotMC' }).count()) === 1 && (await page.getByRole('tab', { name: 'CurseForge' }).count()) === 1);
  check("plugins: no switch about the player's game", !(await text(page)).includes("player's game"), null);
  await page.getByRole('tab', { name: 'Hangar' }).click();
  await page.waitForFunction(() => location.pathname.endsWith('/browse/hangar'), null, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(150);
  check("plugins: Modrinth's entries do not stay under the Hangar tab", (await page.locator('.mci .grid a[href*="/project/modrinth/"]').count()) === 0, await page.locator('.mci .grid a[href*="/project/modrinth/"]').count());
  await page.waitForSelector('.mci .grid a[href*="/project/hangar/"]', { timeout: 30000 }).catch(() => {});
  await settle(page);
  check('plugins: Hangar has its own list', (await page.locator('.mci .grid a[href*="/project/hangar/"]').count()) === 20, await tiles(page).count());
  await shot(page, 'plugins-browse-hangar', { fullPage: true });

  await page.getByLabel('Search plugins on Hangar').fill('viaversion');
  await page.waitForFunction(() => location.search.includes('q=viaversion'), null, { timeout: 5000 }).catch(() => {});
  await settle(page, 900);
  const via = tile(page, 'ViaVersion');
  if ((await via.count()) === 1) {
    await via.getByRole('button', { name: 'Install' }).click();
    await dialog(page).waitFor();
    await page.waitForFunction(() => /goes into the server|cannot be installed/.test(document.querySelector('.mantine-Modal-content')?.innerText ?? ''), null, { timeout: 20000 }).catch(() => {});
    const asked = await text(page, '.mantine-Modal-content');
    check('plugins: the dialog names the plugins folder and Hangar', asked.includes("plugins folder") && asked.includes('Hangar'), asked);
    await dialog(page).getByRole('button', { name: 'Install', exact: true }).click();
    check('plugins: installed from Hangar', await toastSeen(page, 'ViaVersion installed'), (await body(page)).slice(-300));
    const file = await fileOf(S.paper.uuid, 'plugins', 'ViaVersion');
    check('plugins: ...and it is on the server, known as that', file?.enabled === true && ['hangar', 'modrinth'].includes(file.source), file);
  } else {
    check('plugins: ViaVersion is on Hangar', false, await text(page));
  }
}

// plugins from spigotmc
if (wants('spigot')) {
  const browse = `/server/${S.paper.short}/plugins/browse/spigot`;
  await go(page, browse, '.mci .grid a[href*="/project/spigot/"]');
  await settle(page, 900);
  let told = await text(page);
  check('spigot: its tab is open with a list', (await page.locator('.mci .grid a[href*="/project/spigot/"]').count()) >= 10, await tiles(page).count());
  check('spigot: the page says what can be installed from it', told.includes('Spiget') && told.includes('a version behind'), told.slice(0, 700));
  const kept = page.locator('.mci .grid > div', { hasText: 'Kept elsewhere' });
  check('spigot: plugins kept on other sites are marked', (await kept.count()) > 0, await kept.count());
  check('spigot: ...and carry no Install button', (await kept.first().getByRole('button', { name: 'Install' }).count()) === 0, null);
  check('spigot: the others can be installed', (await page.locator('.mci .grid > div', { hasNotText: /Kept elsewhere|On this server|Paid|Not a/ }).first().getByRole('button', { name: 'Install' }).count()) === 1, null);
  check('spigot: nothing runs off the side', (await sideways(page)) <= 1, await sideways(page));
  await shot(page, 'spigot-browse', { fullPage: true });

  await kept.first().locator('a').first().click(); // a plugin the author hosts elsewhere: explained, with the way out
  await page.waitForFunction(() => /\/project\/spigot\/\d+/.test(location.pathname), null, { timeout: 10000 }).catch(() => {});
  await page.waitForSelector('.mci h2', { timeout: 20000 });
  await settle(page, 900);
  told = await text(page);
  check('spigot: its page says why it cannot be installed here', told.includes('keeps the file on another site') && told.includes('Open its download page'), told.slice(0, 600));
  check('spigot: ...and has no Install button', (await page.locator('.mci header').getByRole('button', { name: 'Install', exact: true }).count()) === 0, null);
  await shot(page, 'spigot-kept-elsewhere');

  await go(page, browse, '.mci .grid a[href*="/project/spigot/"]'); // one that can be installed
  await page.getByLabel('Search plugins on SpigotMC').fill('placeholderapi');
  await page.waitForFunction(() => location.search.includes('q=placeholderapi'), null, { timeout: 5000 }).catch(() => {});
  await settle(page, 1200);
  const papi = tile(page, 'PlaceholderAPI');
  if ((await papi.count()) >= 1) {
    await papi.locator('a').first().click();
    await page.waitForSelector('.mci h2', { timeout: 20000 });
    await settle(page, 1200);
    told = await text(page);
    check('spigot: a plugin page with its description', told.includes('PlaceholderAPI') && told.includes('SpigotMC') && told.length > 600, told.slice(0, 400));
    await shot(page, 'spigot-project', { fullPage: true });
    await page.getByRole('tab', { name: 'Versions' }).click();
    await page.waitForFunction(() => /can be fetched from here/.test(document.querySelector('.mci')?.innerText ?? ''), null, { timeout: 20000 }).catch(() => {});
    await settle(page, 600);
    told = await text(page);
    check('spigot: the versions say which one can be fetched and where the others are', told.includes("Only the copy that SpigotMC's index holds can be fetched from here") && told.includes('Older versions are on its SpigotMC page') && (await page.locator('.mci ul.rounded-lg > li').getByRole('button', { name: 'Install' }).count()) === 1, told.slice(0, 900));
    await shot(page, 'spigot-versions', { fullPage: true });

    await page.locator('.mci header').getByRole('button', { name: 'Install', exact: true }).click();
    await dialog(page).waitFor();
    await page.waitForFunction(() => /goes into the server|cannot be installed|Install anyway/.test(document.querySelector('.mantine-Modal-content')?.innerText ?? ''), null, { timeout: 20000 }).catch(() => {});
    await page.waitForTimeout(400);
    const asked = await text(page, '.mantine-Modal-content');
    check("spigot: the dialog says the file is checked against the index's copy, not against SpigotMC", asked.includes("the copy that SpigotMC's index holds") && !asked.includes('SpigotMC published'), asked);
    await shot(page, 'spigot-install-dialog');
    await dialog(page).getByRole('button', { name: /^Install( anyway)?$/ }).click();
    check('spigot: installed', await toastSeen(page, 'PlaceholderAPI installed'), (await body(page)).slice(-300));
    const file = await fileOf(S.paper.uuid, 'plugins', 'PlaceholderAPI');
    check('spigot: ...and it is on the server, known by name', file?.enabled === true && ['spigot', 'modrinth', 'hangar'].includes(file.source), file);
    await go(page, `/server/${S.paper.short}/plugins`, '.mci ul.rounded-lg > li');
    const line = await row(page, 'PlaceholderAPI').innerText();
    check('spigot: the list shows where it came from', /SpigotMC|Modrinth|Hangar/.test(line), line);
    await shot(page, 'spigot-in-the-list', { fullPage: true });
  } else {
    check('spigot: PlaceholderAPI is found by name', false, await text(page));
  }

  await go(page, `/server/${S.forge.short}/plugins/browse/spigot`, '.mci'); // a server that can't use it
  await settle(page);
  check('spigot: a Forge server is told why there is nothing', (await text(page)).includes('does not load plugins'), (await text(page)).slice(0, 400));
}

// a server we know nothing about
if (wants('unknown')) {
  await go(page, `/server/${S.empty.short}/plugins`, '.mci');
  let told = await text(page);
  check('unknown: the page says it could not tell what the server runs', told.includes('could not tell what the server runs') && told.includes('Say what it runs'), told.slice(0, 500));
  check('unknown: ...and offers to find plugins anyway', told.includes('No plugins on this server yet') && told.includes('Find plugins'), told.slice(0, 700));
  await shot(page, 'unknown-server');
  await page.getByRole('button', { name: 'Say what it runs' }).click();
  await dialog(page).waitFor();
  await page.waitForTimeout(300);
  await dialog(page).getByLabel('Server software').click();
  await page.waitForTimeout(300);
  await shot(page, 'choose-software');
  await page.getByRole('option', { name: 'Purpur', exact: true }).click();
  await dialog(page).getByLabel('Minecraft version').click();
  await dialog(page).getByLabel('Minecraft version').fill('1.21.4');
  await page.getByRole('option', { name: '1.21.4', exact: true }).click();
  await dialog(page).getByRole('button', { name: 'Save' }).click();
  await page.waitForFunction(() => document.querySelector('.mci')?.innerText.includes('This server runs Purpur 1.21.4'), null, { timeout: 20000 }).catch(() => {});
  told = await text(page);
  check('unknown: saying what it runs is taken over', told.includes('This server runs Purpur 1.21.4') && told.includes('as you told this page'), told.slice(0, 400));
  await page.getByRole('button', { name: 'Not right?' }).click();
  await dialog(page).waitFor();
  await page.waitForTimeout(300);
  await dialog(page).getByRole('button', { name: 'Work it out again' }).click();
  await page.waitForFunction(() => document.querySelector('.mci')?.innerText.includes('could not tell'), null, { timeout: 20000 }).catch(() => {});
  check('unknown: ...and can be taken back', (await text(page)).includes('could not tell what the server runs'), (await text(page)).slice(0, 300));
}

// a running server
if (wants('running') && S.running) {
  const plugins = `/server/${S.running.short}/plugins`;
  await go(page, plugins, '.mci ul.rounded-lg > li');
  await page.waitForTimeout(2500); // the page learns over its live connection that the server's running
  check('running: known from the Versions install', (await text(page)).includes('This server runs Paper 1.21.4 (installed from this panel)'), (await text(page)).slice(0, 300));
  check('running: no hint before anything is changed', !(await text(page)).includes('Restart it for the changes'), null);
  await row(page, 'LuckPerms').locator('.mantine-Switch-track').click();
  await page.waitForFunction(() => document.querySelector('.mci')?.innerText.includes('Restart it for the changes'), null, { timeout: 20000 }).catch(() => {});
  const told = await text(page);
  check('running: after a change the page says a restart is needed', told.includes('only reads its plugins when it starts') && told.includes('Restart now'), told.slice(0, 500));
  await shot(page, 'running-restart-hint');
  await page.getByRole('button', { name: 'Restart now' }).click();
  check('running: the button restarts the server', await toastSeen(page, 'The server is restarting', 20000), (await body(page)).slice(-300));
  await page.waitForTimeout(800);
  check('running: ...and the hint goes away', !(await text(page)).includes('Restart it for the changes'), (await text(page)).slice(0, 300));
}

// phone, light mode, foxomy theme
if (wants('looks')) {
  const looks = {
    phone: { viewport: { width: 390, height: 844 } },
    light: { scheme: 'light' },
    foxomy: { variant: 'foxomy' },
    'foxomy-phone': { variant: 'foxomy', viewport: { width: 390, height: 844 } },
    'foxomy-light': { variant: 'foxomy', scheme: 'light' },
  };
  for (const [name, options] of Object.entries(looks)) {
    const other = await session(walk.user, walk.password, options);
    await go(other.page, mods, '.mci ul.rounded-lg > li');
    check(`${name}: the list shows`, (await rows(other.page).count()) >= 4, await rows(other.page).count());
    check(`${name}: list without sideways scrolling`, (await sideways(other.page)) <= 0, await sideways(other.page));
    await shot(other.page, `${name}-mods-list`, { fullPage: true });
    await go(other.page, `${mods}/browse`, '.mci .grid > div');
    check(`${name}: browse without sideways scrolling`, (await sideways(other.page)) <= 0, await sideways(other.page));
    await shot(other.page, `${name}-mods-browse`);
    await go(other.page, `${mods}/project/modrinth/${walk.lithium.id}`, '.mci header h2');
    check(`${name}: project without sideways scrolling`, (await sideways(other.page)) <= 0, await sideways(other.page));
    await shot(other.page, `${name}-project`);
    await go(other.page, `/server/${S.forge.short}/plugins`, '.mci section');
    check(`${name}: explanation without sideways scrolling`, (await sideways(other.page)) <= 0, await sideways(other.page));
    await shot(other.page, `${name}-plugins-on-forge`);
    await other.ctx.close();
  }
}

// the admin's switches
if (wants('admin')) {
  const admin = await session(process.env.ADMIN_USER, process.env.ADMIN_PASS);
  await go(admin.page, '/admin/extensions/com.foxomy.minecraft', 'form, .mantine-Switch-root');
  await settle(admin.page, 900);
  const told = await body(admin.page);
  check('admin: the settings page has both new switches', told.includes('Mods page') && told.includes('Plugins page'), told.slice(0, 600));
  await shot(admin.page, 'admin-settings', { fullPage: true });
  await admin.ctx.close();
}

check('no script errors on any page', errors.length === 0, errors.slice(0, 6));
console.log(`\n${pass} passed, ${fails.length} failed`);
for (const fail of fails) console.log('  FAILED:', fail);
await browser.close();
process.exit(fails.length ? 1 : 0);
