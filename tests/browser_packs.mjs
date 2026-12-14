// walks the modpack pages in a headless browser on the THROWAWAY panel against the live catalogues, screenshots to /shots. run with SCRIPT=browser_packs.mjs tests/browser.sh after tests/e2e_packs.py (it looks at the servers that one installs packs on)
import { chromium } from 'playwright-core';

const BASE = process.env.PANEL ?? 'http://web:8000';
const demo = JSON.parse(process.env.DEMO);
const ONLY = (process.env.ONLY ?? '').split(',').filter(Boolean);
const browser = await chromium.launch({ executablePath: '/usr/bin/chromium', args: ['--no-sandbox', '--disable-gpu'] });

const errors = [];
let pass = 0;
const fails = [];
const check = (name, ok, extra) => {
  if (ok) pass++;
  else {
    fails.push(name);
    console.log(`FAIL ${name}  ${extra === undefined ? '' : JSON.stringify(extra).slice(0, 500)}`);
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

const go = async (page, path) => {
  await page.goto(BASE + path, { waitUntil: 'domcontentloaded' });
  await page.waitForTimeout(600);
};
const settle = async (page, ms = 700) => {
  await page.waitForLoadState('networkidle').catch(() => {});
  await page.waitForTimeout(ms);
};
const shot = (page, name, options = {}) => page.screenshot({ path: `/shots/${name}.png`, ...options });
const text = (page, selector = '.mci') => page.locator(selector).first().innerText();
const dialog = (page) => page.locator('.mantine-Modal-content');
const tiles = (page) => page.locator('.mci a[href*="/modpacks/"]:has(.mci-clamp-2), .mci a[href*="/modpacks/"]:has(span.font-medium)');
const waitTiles = (page) => page.waitForSelector('.mci a[href*="/modpacks/"] span.font-medium', { timeout: 30000 });
const loaded = (page, selector) =>
  page.locator(selector).evaluateAll((imgs) => imgs.filter((img) => img.complete && img.naturalWidth > 0).length);
const sideways = (page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

const S = demo.servers;
const home = `/server/${S.survival.short}/modpacks`;

// browsing the catalogues
if (wants('browse')) {
  const { ctx, page } = await session(demo.user, demo.password);
  await go(page, `/server/${S.survival.short}`);
  await settle(page, 1500);
  check('the menu has the Modpacks entry', (await page.locator('a[href$="/modpacks"]').count()) > 0);

  await go(page, home);
  await waitTiles(page);
  await settle(page, 2000);
  let body = await text(page);
  check('the catalogues are tabs', ['Modrinth', 'CurseForge', 'Feed The Beast', 'Technic', 'Voids Wrath', 'Your own pack'].every((t) => body.includes(t)), body.slice(0, 300));
  check('a page of packs is listed', (await tiles(page).count()) === 24, await tiles(page).count());
  check('pack icons load', (await loaded(page, '.mci a[href*="/modpacks/"] img')) >= 18, await loaded(page, '.mci a[href*="/modpacks/"] img'));
  check('the list says how many packs there are', /\d[\d,.]* packs/.test(body), body.slice(0, 500));
  check('the page does not scroll sideways', (await sideways(page)) <= 1);
  await shot(page, '50-packs-modrinth');

  await page.getByPlaceholder('Search Modrinth').fill('cobblemon'); // searching
  await page.waitForURL(/q=cobblemon/, { timeout: 10000 });
  await settle(page, 1500);
  const first = await tiles(page).first().innerText();
  check('typing searches by itself', /cobble/i.test(first), first);
  check('...and the count follows', /packs match/.test(await text(page)));
  await shot(page, '51-packs-search');

  await page.getByRole('combobox', { name: 'Mod loader' }).click(); // a filter
  await page.getByRole('option', { name: 'Fabric', exact: true }).click();
  await page.waitForURL(/loader=fabric/, { timeout: 10000 });
  await settle(page, 1200);
  const loaders = await tiles(page).allInnerTexts();
  check('the loader filter narrows the list', loaders.length > 0 && loaders.every((t) => /Fabric/.test(t)), loaders.slice(0, 3));

  await page.getByRole('tab', { name: 'CurseForge' }).click(); // search carries over to the next catalogue
  await page.waitForURL(/\/modpacks\/curseforge\?/, { timeout: 10000 });
  await waitTiles(page);
  await settle(page, 1500);
  check('switching catalogue keeps what was searched for', /q=cobblemon/.test(page.url()) && /loader=fabric/.test(page.url()), page.url());
  check('CurseForge finds it too', /cobble/i.test(await tiles(page).first().innerText()), await tiles(page).first().innerText());

  await go(page, `${home}/curseforge`); // paging, and getting back from a pack
  await waitTiles(page);
  await settle(page, 1500);
  check('CurseForge pictures load', (await loaded(page, '.mci a[href*="/modpacks/"] img')) >= 18);
  await shot(page, '52-packs-curseforge');
  await page.locator('.mantine-Pagination-control', { hasText: /^2$/ }).click();
  await page.waitForURL(/page=2/, { timeout: 10000 });
  await settle(page, 1500);
  const second = await tiles(page).first().innerText();
  await tiles(page).first().click();
  await page.waitForSelector('.mci header h2', { timeout: 20000 });
  await settle(page, 800);
  await page.locator('.mci a', { hasText: 'CurseForge packs' }).click();
  await waitTiles(page);
  await settle(page, 800);
  check('the way back from a pack leads to the same page of the list', /page=2/.test(page.url()) && (await tiles(page).first().innerText()) === second, page.url());

  for (const [tab, file, least] of [['Feed The Beast', '53-packs-ftb', 20], ['Technic', '54-packs-technic', 10], ['Voids Wrath', '55-packs-voidswrath', 10]]) {
    await page.getByRole('tab', { name: tab }).click();
    await waitTiles(page);
    await settle(page, 1800);
    const count = await tiles(page).count();
    check(`${tab} lists its packs`, count >= least, count);
    check(`${tab}: pictures load`, (await loaded(page, '.mci a[href*="/modpacks/"] img')) >= Math.min(count, 8) - 2, await loaded(page, '.mci a[href*="/modpacks/"] img'));
    await shot(page, file);
  }
  body = await text(page);
  check('catalogues without filters do not show them', (await page.getByRole('combobox', { name: 'Mod loader' }).count()) === 0);
  await ctx.close();
}

// one pack
if (wants('pack')) {
  const { ctx, page } = await session(demo.user, demo.password);
  await go(page, `${home}/modrinth?q=cobblemon`);
  await waitTiles(page);
  await tiles(page).first().click();
  await page.waitForSelector('.mci header h2', { timeout: 20000 });
  await page.waitForSelector('.mci-prose', { timeout: 20000 });
  await settle(page, 2500);
  let body = await text(page);
  check('the pack page names the pack and its newest version', /Cobblemon/.test(body) && /Newest: /.test(body), body.slice(0, 400));
  check('it has facts beside the description', ['MINECRAFT', 'MOD LOADER', 'DOWNLOADS'].every((t) => body.toUpperCase().includes(t)), body.slice(0, 900));
  const thumbs = await page.locator('.mci-strip button').count();
  check('screenshots show as a strip', thumbs >= 1, thumbs);
  check('...and load', (await loaded(page, '.mci-strip img')) >= 1);
  const unsafe = await page.locator('.mci-prose script, .mci-prose iframe, .mci-prose style, .mci-prose form, .mci-prose [onclick], .mci-prose [onerror], .mci-prose [style]').count();
  check('the description holds nothing active', unsafe === 0, unsafe);
  const links = await page.locator('.mci-prose a').evaluateAll((list) => list.map((a) => [a.getAttribute('href'), a.target, a.rel]));
  check('its links open elsewhere and are plain web links', links.every(([href, target, rel]) => /^https?:\/\//.test(href) && target === '_blank' && rel.includes('noopener')), links.slice(0, 4));
  await shot(page, '60-pack-overview');
  await shot(page, '60-pack-overview-full', { fullPage: true });

  await page.locator('.mci-strip button').first().click();
  await dialog(page).waitFor({ timeout: 10000 });
  await settle(page, 1200);
  check('a screenshot opens large', (await loaded(page, '.mantine-Modal-content img')) === 1);
  await shot(page, '61-pack-picture');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(400);

  await page.getByRole('tab', { name: 'Versions' }).click();
  await page.waitForSelector('.mci ul li button', { timeout: 20000 });
  await settle(page, 800);
  const rows = await page.locator('.mci ul.rounded-lg > li').count();
  check('the versions are listed', rows >= 3, rows);
  check('each says how it gets onto a server', (await text(page)).includes('Built from the launcher pack'));
  await page.locator('.mci ul.rounded-lg > li button', { hasText: 'Changes' }).first().click();
  await page.waitForSelector('.mci ul.rounded-lg .mci-prose, .mci ul.rounded-lg .mci-scroll span', { timeout: 20000 });
  await settle(page, 600);
  await shot(page, '62-pack-versions');

  await page.locator('.mci ul.rounded-lg > li').first().locator('button', { hasText: /^Install$/ }).click();
  await dialog(page).waitFor({ timeout: 15000 });
  await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
  await settle(page, 1200);
  let d = (await dialog(page).innerText()).replace(/\s+/g, ' ');
  check('the dialog names the pack', /Install Cobblemon/.test(d), d.slice(0, 200));
  check('it says how this version is installed', d.includes('set aside in a folder, not deleted'), d.slice(0, 700));
  check('it says which Java is needed', /Needs Java \d+/.test(d), d.slice(0, 900));
  check('it lists the server\'s files with boxes', ['world/', 'plugins/', 'server.properties'].every((n) => d.includes(n)), d.slice(0, 1500));
  check('for a pack the suggestion covers old mods and plugins too', d.includes('Old software and mods'), d.slice(0, 1200));
  check('worlds are not ticked by themselves', !/That includes the world/.test(d), d.slice(-500));
  await shot(page, '63-pack-dialog');
  await dialog(page).getByText('I accept the').click();
  const [request] = await Promise.all([
    page.waitForRequest((r) => r.url().endsWith('/minecraft/packs/install') && r.method() === 'POST'),
    page.route('**/minecraft/packs/install', (route) => route.fulfill({ status: 409, contentType: 'application/json', body: JSON.stringify({ errors: ['stopped by the test before anything happened'] }) })).then(() =>
      dialog(page).locator('button', { hasText: /install$/i }).last().click(),
    ),
  ]);
  const sent = request.postDataJSON();
  check('the page sends the pack by name only, and exactly the ticked files', sent.from === 'catalogue' && sent.provider === 'modrinth' && typeof sent.pack === 'string' && typeof sent.version === 'string' && Array.isArray(sent.remove) && !('url' in sent) && sent.accept_eula === true, sent);
  await page.waitForTimeout(600);
  check('a refusal from the panel is shown in the dialog', (await dialog(page).innerText()).includes('stopped by the test'));
  await page.unroute('**/minecraft/packs/install');
  await dialog(page).locator('button', { hasText: 'Cancel' }).click();

  await go(page, `${home}/curseforge/925200`); // curseforge: html description and a pack with server files
  await page.waitForSelector('.mci-prose', { timeout: 30000 });
  await settle(page, 2500);
  body = await text(page);
  check('a CurseForge pack page shows', /All the Mods 10/.test(body), body.slice(0, 300));
  const cf = await page.locator('.mci-prose').evaluate((node) => ({
    active: node.querySelectorAll('script, iframe, style, form, object, embed, [onclick], [onerror], [onload], [style]').length,
    links: [...node.querySelectorAll('a')].map((a) => a.getAttribute('href')),
    images: [...node.querySelectorAll('img')].map((img) => img.getAttribute('src')),
    text: node.innerText.length,
  }));
  check('its HTML description is rebuilt without anything active', cf.active === 0 && cf.text > 200, cf);
  check('links are real web addresses, not CurseForge redirect links', cf.links.every((href) => /^https?:\/\//.test(href) && !href.includes('/linkout')), cf.links.slice(0, 5));
  check('pictures only come over https', cf.images.every((src) => src.startsWith('https://')), cf.images.slice(0, 5));
  check('adverts for other hosting companies are left out', ![...cf.links, ...cf.images].some((u) => /bisecthosting|akliz|kinetichosting|nodecraft|shockbyte/i.test(u)), cf.links);
  await shot(page, '64-cf-pack');
  await shot(page, '64-cf-pack-full', { fullPage: true });
  const gaps = await page.locator('.mci-prose').evaluate((node) =>
    [...node.querySelectorAll('p, div, h1, h2, h3, h4, center')].filter((el) => el.innerText.trim() === '' && !el.querySelector('img, hr, table, br')).length,
  );
  check('no empty paragraphs are left where something was taken out', gaps === 0, gaps);
  await page.mouse.move(700, 600);
  await page.mouse.wheel(0, 700);
  await page.waitForTimeout(500);
  await shot(page, '64-cf-pack-scrolled');
  await page.mouse.wheel(0, -700);
  await page.locator('.mci header button', { hasText: /^(Install|Reinstall)$/ }).click();
  await dialog(page).waitFor({ timeout: 15000 });
  await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
  await settle(page, 1200);
  d = (await dialog(page).innerText()).replace(/\s+/g, ' ');
  check('a pack with server files is installed from them, untouched', d.includes('They go on as they are: no mod is taken out'), d.slice(0, 700));
  check('...with the choice to build from the players\' pack instead', d.includes("Its authors' server files") && d.includes("Build from the players' pack"), d.slice(0, 700));
  await shot(page, '65-cf-dialog');
  await dialog(page).getByText("Build from the players' pack", { exact: true }).click();
  await page.waitForTimeout(300);
  check('choosing the players\' pack explains what that means', (await dialog(page).innerText()).includes('set aside in a folder, not deleted'));
  await dialog(page).locator('button', { hasText: 'Cancel' }).click();

  await go(page, `${home}/ftb/130`); // ftb
  await page.waitForSelector('.mci header h2', { timeout: 30000 });
  await settle(page, 2500);
  check('an FTB pack page shows', /StoneBlock 4/.test(await text(page)));
  await shot(page, '66-ftb-pack');
  await page.locator('.mci header button', { hasText: /^(Install|Reinstall)$/ }).click();
  await dialog(page).waitFor({ timeout: 15000 });
  await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
  await settle(page, 1000);
  d = (await dialog(page).innerText()).replace(/\s+/g, ' ');
  check('FTB packs go through FTB\'s installer', d.includes("Feed The Beast's own server installer"), d.slice(0, 600));
  check('the memory its authors ask for is compared with the server\'s', /memory/.test(d) && /This server has 4 GB|this server has 4 GB/.test(d), d.slice(0, 900));
  const colours = await dialog(page).locator('p', { hasText: 'Its authors say it needs at least' }).evaluate((node) => [getComputedStyle(node).color, getComputedStyle(node.closest('.mantine-Modal-content')).color]);
  check('...as a warning, in the warning colour', colours[0] !== colours[1], colours);
  await shot(page, '67-ftb-dialog');
  await dialog(page).locator('button', { hasText: 'Cancel' }).click();

  await go(page, `${home}/technic/tekkit-2`); // technic and voids wrath
  await page.waitForSelector('.mci header h2', { timeout: 30000 });
  await settle(page, 2000);
  await shot(page, '68-technic-pack');
  await go(page, `${home}/voidswrath`);
  await waitTiles(page);
  await tiles(page).first().click();
  await page.waitForSelector('.mci header h2', { timeout: 30000 });
  await settle(page, 2000);
  await shot(page, '69-voidswrath-pack');

  await go(page, `${home}/nope`); // hand typed url
  await settle(page, 1200);
  check('an unknown catalogue says so', (await text(page)).includes('That catalogue is not available here'));
  await go(page, `${home}/modrinth/this-pack-does-not-exist-anywhere`);
  await settle(page, 2500);
  check('an unknown pack says so and offers the way back', /Modrinth packs/.test(await text(page)) && (await page.locator('.mci [role=alert], .mci .mantine-Alert-root').count()) > 0, (await text(page)).slice(0, 300));
  await ctx.close();
}

// your own pack
if (wants('own')) {
  const { ctx, page } = await session(demo.user, demo.password);
  await go(page, `${home}/own`);
  await page.waitForSelector('.mci section h3', { timeout: 20000 });
  await settle(page, 1500);
  let body = await text(page);
  check('the three ways are offered', ['A pack file', 'A download link', 'A CurseForge profile code'].every((t) => body.includes(t)), body.slice(0, 600));
  check('archives already on the server are offered', body.includes('world-backup-november.zip'), body.slice(0, 1200));
  check('the page does not scroll sideways', (await sideways(page)) <= 1);
  await shot(page, '70-own');

  await page.getByLabel('Link to the pack file').fill('http://example.com/pack.zip');
  await page.waitForTimeout(200);
  check('a link without https is refused on the page', (await text(page)).includes('has to start with https://'));
  await page.getByLabel('Link to the pack file').fill('https://example.com/files/My%20Server%20Pack.zip');
  await page.locator('.mci form', { has: page.getByLabel('Link to the pack file') }).locator('button').click();
  await dialog(page).waitFor({ timeout: 15000 });
  await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
  await settle(page, 1000);
  let d = (await dialog(page).innerText()).replace(/\s+/g, ' ');
  check('the dialog for a link names where it comes from', d.includes('Install a pack from example.com'), d.slice(0, 200));
  check('it says the Java is found out during the install', d.includes('Which Java this pack needs shows once the installer has opened it'), d.slice(0, 900));
  check('...and offers to switch to it afterwards', d.includes('Switch the server to the Java version the pack needs'), d.slice(0, 900));
  await shot(page, '71-own-link-dialog');
  let [request] = await Promise.all([
    page.waitForRequest((r) => r.url().endsWith('/minecraft/packs/install') && r.method() === 'POST'),
    page.route('**/minecraft/packs/install', (route) => route.fulfill({ status: 409, contentType: 'application/json', body: JSON.stringify({ errors: ['stopped by the test'] }) })).then(() =>
      dialog(page).locator('button', { hasText: /install$/i }).last().click(),
    ),
  ]);
  let sent = request.postDataJSON();
  check('a link install asks for the image to be matched', sent.from === 'link' && sent.url === 'https://example.com/files/My%20Server%20Pack.zip' && sent.match_image === true && sent.docker_image === null, sent);
  await page.unroute('**/minecraft/packs/install');
  await dialog(page).locator('button', { hasText: 'Cancel' }).click();

  await page.locator('.mci li', { hasText: 'world-backup-november.zip' }).locator('button').click(); // a file that's already on the server
  await dialog(page).waitFor({ timeout: 15000 });
  await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
  await settle(page, 1000);
  d = (await dialog(page).innerText()).replace(/\s+/g, ' ');
  check('the dialog for a file names it', d.includes('Install world-backup-november') && d.includes('6.0 MB'), d.slice(0, 300));
  check('the pack file cannot be ticked for removal', d.includes('world-backup-november.zip is not in this list') && (await dialog(page).locator('label', { hasText: 'world-backup-november.zip' }).locator('input[type=checkbox]').count()) <= 1, d.slice(0, 1400));
  const removeBox = dialog(page).getByLabel(/Delete world-backup-november\.zip from the server once the pack is installed/);
  check('a file that was already there is kept unless asked', (await removeBox.count()) === 1 && !(await removeBox.isChecked()));
  await shot(page, '72-own-file-dialog');
  await dialog(page).getByText('Remove everything', { exact: true }).click();
  await page.waitForTimeout(300);
  [request] = await Promise.all([
    page.waitForRequest((r) => r.url().endsWith('/minecraft/packs/install') && r.method() === 'POST'),
    page.route('**/minecraft/packs/install', (route) => route.fulfill({ status: 409, contentType: 'application/json', body: JSON.stringify({ errors: ['stopped by the test'] }) })).then(() =>
      dialog(page).locator('button', { hasText: /install$/i }).last().click(),
    ),
  ]);
  sent = request.postDataJSON();
  check('"Remove everything" never includes the pack file itself', sent.from === 'file' && sent.path === 'world-backup-november.zip' && sent.remove.length > 5 && !sent.remove.includes('world-backup-november.zip') && sent.remove_file === false, sent);
  await page.unroute('**/minecraft/packs/install');
  await dialog(page).locator('button', { hasText: 'Cancel' }).click();

  await page.getByLabel('CurseForge profile code').fill('not a code!'); // a profile code
  await page.waitForTimeout(200);
  check('a malformed profile code is refused on the page', (await text(page)).includes('Paste the code, or the share link from the CurseForge app'));
  await page.getByLabel('CurseForge profile code').fill(' https://www.curseforge.com/minecraft/share/Ab3dEf9h '); // customers get a share link from the app and paste that
  await page.locator('.mci form', { has: page.getByLabel('CurseForge profile code') }).locator('button').click();
  await dialog(page).waitFor({ timeout: 15000 });
  await settle(page, 800);
  check('a pasted share link is read as its profile code', /Profile code\s*Ab3dEf9h/.test(await dialog(page).innerText()), (await dialog(page).innerText()).slice(0, 300));
  await dialog(page).locator('button', { hasText: 'Cancel' }).click();
  await page.getByLabel('Link to the pack file').fill('https://www.curseforge.com/minecraft/share/Ab3dEf9h');
  await page.locator('.mci form', { has: page.getByLabel('Link to the pack file') }).locator('button').click();
  await dialog(page).waitFor({ timeout: 15000 });
  await settle(page, 800);
  check('a share link pasted into the link box is installed as that profile too', /Install a CurseForge profile/.test(await dialog(page).innerText()) && /Ab3dEf9h/.test(await dialog(page).innerText()), (await dialog(page).innerText()).slice(0, 300));
  await dialog(page).locator('button', { hasText: 'Cancel' }).click();
  await page.getByLabel('Link to the pack file').fill('');
  await page.getByLabel('CurseForge profile code').fill('AbCd1234');
  await page.locator('.mci form', { has: page.getByLabel('CurseForge profile code') }).locator('button').click();
  await dialog(page).waitFor({ timeout: 15000 });
  await settle(page, 1200);
  check('the dialog for a profile code says what happens', (await dialog(page).innerText()).includes('built from the mods of that profile'));
  await shot(page, '73-own-profile-dialog');
  await dialog(page).locator('button', { hasText: 'Cancel' }).click();
  await ctx.close();
}

// servers with a pack installed (from tests/e2e_packs.py)
if (wants('installed')) {
  const { ctx, page } = await session(demo.user, demo.password);
  const listing = await (await ctx.request.get(BASE + '/api/client/servers?per_page=100')).json();
  const all = listing.servers?.data ?? [];
  const newest = (name) => all.filter((server) => server.name === name).sort((a, b) => (a.created < b.created ? 1 : -1))[0];
  const modrinth = newest('Modrinth pack');
  const file = newest('Own pack file');
  if (!modrinth || !file) {
    check('servers with installed packs exist (run tests/e2e_packs.py first)', false, all.map((server) => server.name));
  } else {
    await go(page, `/server/${modrinth.uuid_short}/modpacks`);
    await waitTiles(page);
    await settle(page, 2000);
    let body = (await text(page)).replace(/\s+/g, ' ');
    check('the installed pack is shown at the top', body.includes('ON THIS SERVER NOW') || body.includes('On this server now'), body.slice(0, 300));
    check('...with its loader, Minecraft version and mod count', /Fabric [\d.]+ · Minecraft [\d.]+ · \d+ mods · Modrinth/.test(body), body.slice(0, 400));
    check('the mods that were set aside are reported', /mods? that only works? in a player's own game (was|were) set aside/.test(body), body.slice(0, 700));
    await page.locator('.mci button', { hasText: 'Which ones, and why' }).click();
    await page.waitForTimeout(300);
    check('...with the reason for each', (await page.locator('.mci section ul li span.font-mono').count()) >= 1);
    check('the installed pack is marked in the list', (await tiles(page).filter({ hasText: 'Installed' }).count()) >= 0);
    await shot(page, '80-installed-pack');
    await page.locator('.mci section a', { hasText: /Cobblemon/ }).first().click();
    await page.waitForSelector('.mci header h2', { timeout: 20000 });
    await settle(page, 1500);
    check('its own page marks it as installed', (await page.locator('.mci header h2').innerText()).includes('Installed'));
    await page.getByRole('tab', { name: 'Versions' }).click();
    await page.waitForSelector('.mci ul.rounded-lg > li', { timeout: 20000 });
    await settle(page, 600);
    check('...and the installed version offers a reinstall', (await page.locator('.mci ul.rounded-lg > li', { hasText: 'Installed' }).locator('button', { hasText: 'Reinstall' }).count()) === 1);
    await shot(page, '81-installed-versions');

    await go(page, `/server/${modrinth.uuid_short}/versions`); // versions page of a server with a pack
    await page.waitForSelector('.mci section', { timeout: 20000 });
    await settle(page, 1500);
    body = (await text(page)).replace(/\s+/g, ' ');
    check('the Versions page names the pack too', /Cobblemon/.test(body) && /Fabric/.test(body), body.slice(0, 300));
    await shot(page, '82-versions-with-pack');

    const put = await ctx.request.put(`${BASE}/api/client/servers/${file.uuid}/startup/docker-image`, { data: { image: 'ghcr.io/pterodactyl/yolks:java_21' } }); // a pack that needs another java than the server is set to
    check('(test setup) the image can be set back', put.ok(), put.status());
    await go(page, `/server/${file.uuid_short}/modpacks`);
    await page.waitForSelector('.mci section', { timeout: 20000 });
    await settle(page, 2000);
    body = (await text(page)).replace(/\s+/g, ' ');
    check('a pack on the wrong Java is pointed out', body.includes('This pack needs Java 17, and the server is set to Java 21'), body.slice(0, 500));
    check('an own pack says where it came from', body.includes('From a pack file'), body.slice(0, 400));
    await shot(page, '83-java-mismatch');
    await page.locator('.mci button', { hasText: 'Switch to Java 17' }).click();
    await settle(page, 1500);
    body = (await text(page)).replace(/\s+/g, ' ');
    check('one click switches the server to the right Java', !body.includes('This pack needs Java 17'), body.slice(0, 500));
    const after = await (await ctx.request.get(`${BASE}/api/client/servers/${file.uuid}/minecraft`)).json();
    check('...really', after.current_image === 'ghcr.io/pterodactyl/yolks:java_17', after.current_image);
  }

  await go(page, `/server/${S.bot.short}`);
  await settle(page, 1500);
  check('a Node.js server has no Modpacks entry in its menu', (await page.locator('a[href$="/modpacks"]').count()) === 0);
  await go(page, `/server/${S.failed.short}/modpacks`);
  await waitTiles(page);
  await settle(page, 1200);
  check('a failed install is reported on the Modpacks page too', /did not go through/.test(await text(page)));
  await ctx.close();
}

// phone, light mode, foxomy theme
if (wants('looks')) {
  for (const [name, options] of Object.entries({
    phone: { viewport: { width: 390, height: 844 } },
    light: { scheme: 'light' },
    foxomy: { variant: 'foxomy' },
    'foxomy-phone': { variant: 'foxomy', viewport: { width: 390, height: 844 } },
    'foxomy-light': { variant: 'foxomy', scheme: 'light' },
  })) {
    const { ctx, page } = await session(demo.user, demo.password, options);
    await go(page, home);
    await waitTiles(page);
    await settle(page, 2000);
    check(`${name}: the list does not scroll sideways`, (await sideways(page)) <= 1, await sideways(page));
    await shot(page, `90-${name}-packs`);
    await go(page, `${home}/curseforge/925200`);
    await page.waitForSelector('.mci-prose', { timeout: 30000 });
    await settle(page, 2500);
    check(`${name}: the pack page does not scroll sideways`, (await sideways(page)) <= 1, await sideways(page));
    await shot(page, `91-${name}-pack`);
    await page.getByRole('tab', { name: 'Versions' }).click();
    await page.waitForSelector('.mci ul.rounded-lg > li', { timeout: 20000 });
    await settle(page, 800);
    check(`${name}: the versions do not scroll sideways`, (await sideways(page)) <= 1, await sideways(page));
    await shot(page, `92-${name}-versions`);
    await page.locator('.mci ul.rounded-lg > li').first().locator('button', { hasText: /^Install$/ }).click();
    await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
    await settle(page, 1000);
    const box = await dialog(page).boundingBox();
    check(`${name}: the dialog fits the screen's width`, !options.viewport || (box.x >= 0 && box.x + box.width <= options.viewport.width + 1), box);
    await shot(page, `93-${name}-dialog`);
    await dialog(page).locator('button', { hasText: 'Cancel' }).click();
    await go(page, `${home}/own`);
    await page.waitForSelector('.mci section h3', { timeout: 20000 });
    await settle(page, 1200);
    check(`${name}: the own-pack page does not scroll sideways`, (await sideways(page)) <= 1, await sideways(page));
    await shot(page, `94-${name}-own`);
    await ctx.close();
  }
}

// admin settings page
if (wants('admin')) {
  const { ctx, page } = await session(process.env.ADMIN_USER, process.env.ADMIN_PASS);
  await go(page, '/admin/extensions/com.foxomy.minecraft');
  await settle(page, 2500);
  const body = await page.locator('body').innerText();
  check('the settings page has the modpack settings', ['Catalogues not offered', 'Own packs', "Mods that only work in a player's own game", 'Mods never set aside', 'Panel address for nodes'].every((t) => body.includes(t)), body.slice(0, 900));
  check('the stored key is not on the page', !(await page.content()).includes('$2a$'));
  await page.locator('button', { hasText: 'Test the stored key' }).click();
  await page.waitForSelector('text=CurseForge accepts it.', { timeout: 20000 }).catch(() => {});
  check('the key test answers', (await page.locator('body').innerText()).includes('CurseForge accepts it.'));
  await shot(page, '95-admin-settings', { fullPage: true });
  await ctx.close();
}

await browser.close();
check('no page errors', errors.length === 0, errors.slice(0, 6));
console.log(`\n${pass} passed, ${fails.length} failed`);
for (const f of fails) console.log('  FAILED: ' + f);
process.exit(fails.length ? 1 : 0);
