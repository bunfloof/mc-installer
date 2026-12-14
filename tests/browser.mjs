// walks the versions page and the settings page in a headless browser on the THROWAWAY panel, screenshots to /shots. run it with tests/browser.sh, which makes the demo servers first (tests/demo.py)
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

const S = demo.servers;

// versions page, default look
if (wants('home')) {
  const { ctx, page } = await session(demo.user, demo.password);
  await go(page, `/server/${S.survival.short}/versions`);
  await page.waitForSelector('.mci section', { timeout: 20000 });
  await settle(page, 1500);
  const body = await text(page);
  check('the current software is named', /Paper/.test(body) && /Minecraft 1\.21\.4/.test(body), body.slice(0, 300));
  check('it says it was installed from here', /Installed from here/.test(body), body.slice(0, 300));
  check('the groups are listed', ['Recommended', 'Established', 'Experimental'].every((g) => body.includes(g)), body.slice(0, 400));
  check('the installed software is marked', (await page.locator('.mci a', { hasText: 'Paper' }).first().innerText()).includes('Installed'));
  check('the menu has the Versions entry', (await page.locator('a[href$="/versions"]').count()) > 0);
  const icons = await page.locator('.mci img').evaluateAll((imgs) => imgs.filter((img) => img.complete && img.naturalWidth > 0).length);
  check('software icons load', icons >= 10, icons);
  await shot(page, '01-versions-home');
  await shot(page, '01-versions-home-full', { fullPage: true });

  await page.locator('.mci a', { hasText: 'Paper' }).first().click(); // one software type
  await page.waitForSelector('.mci button.rounded-lg', { timeout: 20000 });
  await settle(page);
  let versions = await page.locator('.mci button.rounded-lg').count();
  check('Paper lists its release versions', versions > 20, versions);
  check('no snapshots until asked for', (await page.locator('.mci button.rounded-lg', { hasText: 'Snapshot' }).count()) === 0);
  check('the installed version is marked', (await page.locator('.mci button.rounded-lg', { hasText: 'Installed' }).innerText()).startsWith('1.21.4'));
  await shot(page, '02-paper-versions');
  await page.getByLabel('Snapshots').check({ force: true });
  await page.waitForTimeout(300);
  check('snapshots show when asked for', (await page.locator('.mci button.rounded-lg', { hasText: 'Snapshot' }).count()) > 0);
  await page.getByLabel('Snapshots').uncheck({ force: true });
  await page.getByPlaceholder('Find a version').fill('1.20');
  await page.waitForTimeout(300);
  const found = await page.locator('.mci button.rounded-lg').allInnerTexts();
  check('the search narrows the list', found.length > 0 && found.every((t) => t.includes('1.20')), found.slice(0, 5));
  await page.getByPlaceholder('Find a version').fill('');

  await page.locator('.mci button.rounded-lg', { hasText: /^1\.20\.1/ }).first().click(); // the install dialog
  await dialog(page).waitFor({ timeout: 15000 });
  await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
  await settle(page, 1200);
  let d = await dialog(page).innerText();
  check('the dialog names what is installed', d.includes('Install Paper 1.20.1'), d.slice(0, 200));
  check('it says which Java is needed and that the server switches', /Needs Java 17/.test(d) && /switches from Java 21 to Java 17/.test(d), d.slice(0, 600));
  check('it warns that worlds cannot go back to an older version', d.includes('older than what the server runs now (Minecraft 1.21.4)'), d.slice(0, 900));
  check('every top-level item is listed with a size', ['world/', 'world_nether/', 'plugins/', 'server.properties', 'notes.txt', 'libraries/', 'logs/'].every((n) => d.includes(n)), d.slice(0, 1500));
  check('only the old software is ticked to begin with', /3 items \(104 MB\) will be moved to this server's trash and kept there for 7 days/.test(d.replace(/\s+/g, ' ')), d.slice(-700));
  check('the jar the install replaces is not a box', d.includes('Replaced by the install itself: server.jar'), d.slice(-500));
  check('the install button is in view without scrolling the dialog', await dialog(page).locator('button', { hasText: /install$/i }).last().isVisible() // whether the server's running comes from wings' live connection, which the fake node doesn't have, so the "Stop server and install" wording isn't covered here
    && (await dialog(page).locator('button', { hasText: /install$/i }).last().boundingBox()).y < 900);
  await shot(page, '03-dialog');

  await dialog(page).locator('label', { hasText: 'world_nether/' }).locator('input[type=checkbox]').check({ force: true }); // ticking a world
  await page.waitForTimeout(250);
  d = (await dialog(page).innerText()).replace(/\s+/g, ' ');
  check('ticking a world is called out by name', d.includes('That includes the world world_nether'), d.slice(-500));
  check('the choice is now shown as the customer\'s own', d.includes('My own choice'), d.slice(0, 900));
  await shot(page, '04-dialog-world-ticked');

  await dialog(page).getByText('Remove everything', { exact: true }).click();
  await page.waitForTimeout(250);
  d = (await dialog(page).innerText()).replace(/\s+/g, ' ');
  check('"Remove everything" ticks every box and names the worlds', /That includes the worlds world, world_nether, world_the_end/.test(d), d.slice(-500));
  await shot(page, '05-dialog-everything');
  await dialog(page).getByText('Keep everything', { exact: true }).click();
  await page.waitForTimeout(250);
  d = (await dialog(page).innerText()).replace(/\s+/g, ' ');
  check('"Keep everything" unticks all', d.includes('Nothing will be removed.'), d.slice(-400));
  await dialog(page).getByText('What changed in this build').click().catch(() => {});
  await page.waitForTimeout(200);
  await shot(page, '06-dialog-keep');
  await dialog(page).locator('button', { hasText: 'Cancel' }).click();

  await go(page, `/server/${S.survival.short}/versions/fabric`); // switching to software that keeps the nether somewhere else
  await page.waitForSelector('.mci button.rounded-lg', { timeout: 20000 });
  await page.locator('.mci button.rounded-lg', { hasText: /^1\.21\.4/ }).first().click();
  await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
  await settle(page, 1000);
  d = (await dialog(page).innerText()).replace(/\s+/g, ' ');
  check('going from Paper to Fabric explains the Nether and End folders', d.includes('world_nether and world_the_end are folders that Paper and Spigot keep the Nether and the End in'), d.slice(0, 900));
  await shot(page, '07-dialog-fabric');
  await dialog(page).locator('button', { hasText: 'Cancel' }).click();

  await go(page, `/server/${S.survival.short}/versions/velocity`); // a proxy
  await page.waitForSelector('.mci button.rounded-lg', { timeout: 20000 });
  await settle(page);
  await shot(page, '08-velocity-versions');
  await page.locator('.mci button.rounded-lg').first().click();
  await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
  await settle(page, 800);
  d = (await dialog(page).innerText()).replace(/\s+/g, ' ');
  check('a proxy does not ask for the Minecraft EULA', !d.includes('Minecraft EULA') && d.includes('is a proxy'), d.slice(0, 600));
  await dialog(page).locator('button', { hasText: 'Cancel' }).click();
  await ctx.close();
}

// other servers
if (wants('others')) {
  const { ctx, page } = await session(demo.user, demo.password);
  await go(page, `/server/${S.uploaded.short}/versions`);
  await page.waitForSelector('.mci section', { timeout: 20000 });
  await settle(page, 1200);
  let body = await text(page);
  check('a jar uploaded by hand is recognised', /Paper/.test(body) && body.includes('Recognised from the server jar'), body.slice(0, 300));
  await shot(page, '10-recognised');

  await go(page, `/server/${S.fresh.short}/versions`);
  await page.waitForSelector('.mci section', { timeout: 20000 });
  await settle(page, 800);
  body = await text(page);
  check('an empty server says nothing is installed yet', body.includes('Nothing the installer recognises'), body.slice(0, 300));
  await shot(page, '11-empty-server');
  await page.locator('.mci a', { hasText: 'NeoForge' }).first().click();
  await page.waitForSelector('.mci button.rounded-lg', { timeout: 20000 });
  await page.locator('.mci button.rounded-lg').first().click();
  await page.waitForSelector('.mantine-Modal-content', { timeout: 15000 });
  await settle(page, 1500);
  let d = (await dialog(page).innerText()).replace(/\s+/g, ' ');
  check('an empty server has nothing to remove', d.includes('there is nothing to remove') || d.includes('The server\'s folder is empty'), d.slice(0, 900));
  check('the button just says Install when the server is off', (await dialog(page).locator('button', { hasText: /^Install$/ }).count()) === 1);
  await shot(page, '12-dialog-empty-server');
  await dialog(page).locator('button', { hasText: 'Cancel' }).click();

  await go(page, `/server/${S.failed.short}/versions`);
  await page.waitForSelector('.mci section', { timeout: 20000 });
  await settle(page, 800);
  body = (await text(page)).replace(/\s+/g, ' ');
  check('a failed install says the files were put back', /did not go through/.test(body) && /2 items that had been moved to the trash for it were put back/.test(body), body.slice(0, 500));
  await shot(page, '13-failed-install');

  await go(page, `/server/${S.no_trash.short}/versions/paper`);
  await page.waitForSelector('.mci button.rounded-lg', { timeout: 20000 });
  await page.locator('.mci button.rounded-lg', { hasText: /^1\.21\.4/ }).first().click();
  await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
  await settle(page, 800);
  await dialog(page).locator('label', { hasText: 'plugins/' }).locator('input[type=checkbox]').check({ force: true });
  await page.waitForTimeout(250);
  d = (await dialog(page).innerText()).replace(/\s+/g, ' ');
  check('without a trash the dialog says the removal is for good', d.includes('will be deleted for good') && d.includes('I understand that the ticked files are deleted for good'), d.slice(-600));
  check('...and the install button waits for that to be confirmed', await dialog(page).locator('button', { hasText: /^Install$/ }).isDisabled());
  await shot(page, '14-dialog-no-trash');
  await dialog(page).getByLabel('I understand that the ticked files are deleted for good.').check({ force: true });
  check('...then it is enabled', await dialog(page).locator('button', { hasText: /^Install$/ }).isEnabled());
  await dialog(page).locator('button', { hasText: 'Cancel' }).click();

  await go(page, `/server/${S.bot.short}`); // a server that doesn't run java
  await settle(page, 1500);
  check('a Node.js server has no Versions entry in its menu', (await page.locator('a[href$="/versions"]').count()) === 0);
  await go(page, `/server/${S.bot.short}/versions`);
  await settle(page, 1500);
  body = await page.locator('body').innerText();
  check('...and the page itself says why when opened by hand', body.includes('does not run Java'), body.slice(0, 400));
  await shot(page, '15-not-java');
  await ctx.close();
}

// install from the page
if (wants('install')) {
  const { ctx, page } = await session(demo.user, demo.password);
  await go(page, `/server/${S.uploaded.short}/versions/purpur`);
  await page.waitForSelector('.mci button.rounded-lg', { timeout: 20000 });
  await page.locator('.mci button.rounded-lg', { hasText: /^1\.21\.4/ }).first().click();
  await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
  await settle(page, 800);
  await dialog(page).locator('label', { hasText: 'logs/' }).locator('input[type=checkbox]').check({ force: true });
  await dialog(page).getByText('I accept the').click();
  const [request] = await Promise.all([
    page.waitForRequest((r) => r.url().endsWith('/minecraft/software/install') && r.method() === 'POST'),
    dialog(page).locator('button', { hasText: /^Install$/ }).click(),
  ]);
  const sent = request.postDataJSON();
  check('the page sends exactly the ticked names', JSON.stringify(sent.remove) === JSON.stringify(['logs']) && sent.accept_eula === true && sent.software === 'PURPUR', sent);
  await page.waitForURL(new RegExp(`/server/${S.uploaded.short}$`), { timeout: 20000 });
  await settle(page, 1500);
  check('afterwards the customer is on the console, where the install shows', page.url().endsWith(`/server/${S.uploaded.short}`), page.url());
  await shot(page, '20-after-install-click');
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
    await go(page, `/server/${S.survival.short}/versions`);
    await page.waitForSelector('.mci section', { timeout: 20000 });
    await settle(page, 1500);
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
    check(`${name}: the page does not scroll sideways`, overflow <= 1, overflow);
    await shot(page, `30-${name}-home`);
    await page.locator('.mci a', { hasText: 'Paper' }).first().click();
    await page.waitForSelector('.mci button.rounded-lg', { timeout: 20000 });
    await settle(page, 600);
    await shot(page, `31-${name}-versions`);
    await page.locator('.mci button.rounded-lg', { hasText: /^1\.20\.1/ }).first().click();
    await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
    await settle(page, 1000);
    const box = await dialog(page).boundingBox();
    check(`${name}: the dialog fits the screen's width`, box.x >= 0 && box.x + box.width <= options.viewport?.width + 1 || !options.viewport, box);
    await shot(page, `32-${name}-dialog`);
    await ctx.close();
  }
}

// admin settings page
if (wants('admin')) {
  const { ctx, page } = await session(process.env.ADMIN_USER, process.env.ADMIN_PASS);
  await go(page, '/admin/extensions/com.foxomy.minecraft');
  await settle(page, 2000);
  const body = await page.locator('body').innerText();
  check('the settings page shows its sections', ['Pages', 'Removing files', 'Downloads', 'CurseForge'].every((t) => body.includes(t)), body.slice(0, 600));
  check('the neutral default name is shown as the placeholder', (await page.getByLabel('Name sent to download services').getAttribute('placeholder'))?.startsWith('minecraft-server-installer/'));
  await shot(page, '40-admin-settings', { fullPage: true });
  await ctx.close();
}

await browser.close();
check('no page errors', errors.length === 0, errors.slice(0, 6));
console.log(`\n${pass} passed, ${fails.length} failed`);
for (const f of fails) console.log('  FAILED: ' + f);
process.exit(fails.length ? 1 : 0);
