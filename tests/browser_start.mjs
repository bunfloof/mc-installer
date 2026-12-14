// headless walk: a ./run.sh server still gets our pages, is told what an install does to its start cmd and sees it in the dialog. admin picks eggs and the menu follows. run: realnode.py up; browser_start.py
import { chromium } from 'playwright-core';

const BASE = process.env.PANEL ?? 'http://web:8000';
const S = JSON.parse(process.env.START);
const browser = await chromium.launch({ executablePath: '/usr/bin/chromium', args: ['--no-sandbox', '--disable-gpu'] });

let pass = 0;
const fails = [];
const errors = [];
const check = (name, ok, extra) => {
  if (ok) {
    pass++;
    console.log(`ok   ${name}`);
  } else {
    fails.push(name);
    console.log(`FAIL ${name}  ${extra === undefined ? '' : JSON.stringify(extra).slice(0, 600)}`);
  }
  return ok;
};

async function session(user, password) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  const login = await ctx.request.post(BASE + '/api/auth/login', { data: { user, password, captcha: null } });
  if (!login.ok()) throw new Error('login failed ' + login.status());
  const page = await ctx.newPage();
  page.on('pageerror', (e) => errors.push(String(e).slice(0, 300)));
  return { ctx, page };
}
const go = async (page, path) => {
  await page.goto(BASE + path, { waitUntil: 'domcontentloaded' });
  await page.waitForLoadState('networkidle').catch(() => {});
  await page.waitForTimeout(1200);
};
const flat = async (locator) => (await locator.innerText()).replace(/\s+/g, ' ');
const shot = (page, name, options = {}) => page.screenshot({ path: `/shots/${name}.png`, ...options });
const menu = async (page) => {
  const found = [];
  for (const name of ['versions', 'modpacks', 'mods', 'plugins']) {
    if ((await page.locator(`a[href$="/${name}"]`).count()) > 0) found.push(name);
  }
  return found;
};

// 1. script started server
const owner = await session(S.user, S.password);
let page = owner.page;
await go(page, `/server/${S.script.short}/versions`);
await page.waitForSelector('.mci', { timeout: 30000 });
check('a server started by ./run.sh has all four entries in its menu', (await menu(page)).length === 4, await menu(page));
let body = await flat(page.locator('.mci').first());
check('the Versions page says it starts with a command of its own', body.includes('starts with a command of its own') && body.includes('./run.sh'), body.slice(0, 400));
check('...and that nothing changes until an install', body.includes('Nothing changes until you install'));
await shot(page, 'start-1-versions-notice');

await page.locator('.mci a', { hasText: 'Paper' }).first().click();
await page.waitForSelector('.mci button.rounded-lg', { timeout: 20000 });
await page.locator('.mci button.rounded-lg', { hasText: /^1\.21\.4/ }).first().click();
const dialog = page.locator('.mantine-Modal-content');
await dialog.waitFor({ timeout: 15000 });
await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
await page.waitForTimeout(1200);
let d = await flat(dialog);
check('the install dialog has a Start command part', /Start command/i.test(d) && d.includes('typed in by hand'), d.slice(0, 500));
check('...showing the command now and the one after', d.includes('./run.sh') && d.includes(S.standard), d.slice(0, 900));
check('...and that a failed install leaves it alone', d.includes('If the install fails, the start command stays as it is'));
check('the Install button is enabled for the owner', await dialog.locator('button', { hasText: /^Install$/ }).isEnabled());
await dialog.getByText('Start command', { exact: false }).first().scrollIntoViewIfNeeded();
await shot(page, 'start-2-install-dialog');
await page.keyboard.press('Escape');

await go(page, `/server/${S.script.short}/modpacks`);
await page.waitForSelector('.mci', { timeout: 30000 });
body = await flat(page.locator('.mci').first());
check('the Modpacks page says the same', body.includes('starts with a command of its own'), body.slice(0, 300));

await go(page, `/server/${S.bot.short}`);
check('a bot has none of the entries', (await menu(page)).length === 0, await menu(page));
await go(page, `/server/${S.forge.short}`);
check('a Forge server has them', (await menu(page)).length === 4, await menu(page));

// 2. admin picks the eggs
const admin = await session(S.admin, S.admin_password);
const settings = admin.page;
await go(settings, '/admin/extensions/com.foxomy.minecraft');
await settings.waitForTimeout(1500);
const picker = settings.getByRole('combobox', { name: 'Server types the pages are for' });
check('the settings page has the server type picker', (await picker.count()) === 1);
check('...empty means every server type that starts Java', (await picker.getAttribute('placeholder')) === 'Every server type that starts Java');
await picker.click();
await picker.fill('Forge');
await settings.waitForTimeout(500);
const options = await settings.locator('[role=option]:visible').allInnerTexts();
check('typing narrows the list to matching server types', options.length > 0 && options.every((name) => /forge/i.test(name)), options.slice(0, 6));
await shot(settings, 'start-3-admin-picker');
await settings.locator('[role=option]:visible', { hasText: /^Forge · / }).first().click();
await settings.keyboard.press('Escape');
await settings.waitForTimeout(300);
await shot(settings, 'start-4-admin-chosen');
await settings.locator('button[type=submit]', { hasText: /save/i }).first().click();
await settings.waitForTimeout(2000);
const saved = await (await admin.ctx.request.get(BASE + '/api/admin/extensions/com.foxomy.minecraft/settings')).json();
check('saving stores the choice', JSON.stringify(saved.settings.eggs) === JSON.stringify([S.forge_egg]), saved.settings.eggs);

// 3. menu follows the pick
await go(page, `/server/${S.forge.short}`);
check('with Forge chosen: the Forge server keeps its entries', (await menu(page)).length === 4, await menu(page));
await go(page, `/server/${S.script.short}`);
check('...and a server of another type has none', (await menu(page)).length === 0, await menu(page));
await go(page, `/server/${S.script.short}/versions`);
await page.waitForSelector('.mci', { timeout: 30000 });
body = await flat(page.locator('.mci').first());
check('its Versions address, typed by hand, says the installer is not switched on for it', body.includes('not switched on for this server type'), body.slice(0, 300));
await shot(page, 'start-5-not-offered');

await browser.close();
check('no page errors', errors.length === 0, errors.slice(0, 6));
console.log(`\n${pass} passed, ${fails.length} failed`);
for (const f of fails) console.log('  FAILED: ' + f);
process.exit(fails.length ? 1 : 0);
