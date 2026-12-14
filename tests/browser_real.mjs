// a customer's own pack install on a REAL node in a headless browser: upload on the page, install, watch it, server runs on the java the pack needs. then a dead link, server has to come out unlocked with the reason shown. run: realnode.py up; browser_real.py
import { chromium } from 'playwright-core';

const BASE = process.env.PANEL ?? 'http://web:8000';
const real = JSON.parse(process.env.REAL);
const browser = await chromium.launch({ executablePath: '/usr/bin/chromium', args: ['--no-sandbox', '--disable-gpu'] });

let pass = 0;
const fails = [];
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

const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
const login = await ctx.request.post(BASE + '/api/auth/login', { data: { user: real.user, password: real.password, captcha: null } });
if (!login.ok()) throw new Error('login failed ' + login.status());
const page = await ctx.newPage();
const errors = [];
page.on('pageerror', (e) => errors.push(String(e).slice(0, 300)));

const home = `/server/${real.short}`;
const api = async (path) => {
  const r = await ctx.request.get(`${BASE}/api/client/servers/${real.uuid}${path}`);
  return { status: r.status(), body: await r.json().catch(() => null) };
};
const shot = (name) => page.screenshot({ path: `/shots/${name}.png` });
const dialog = () => page.locator('.mantine-Modal-content');
const text = async (selector = 'body') => (await page.locator(selector).first().innerText()).replace(/\s+/g, ' ');
const outcomePlan = async () => (await api('/minecraft')).body?.outcome?.plan ?? null;
const waitForOutcome = async (before, seconds = 600) => {
  for (let i = 0; i < seconds / 3; i++) {
    const got = await api('/minecraft');
    if (got.status === 200 && got.body.outcome && got.body.outcome.plan !== before && !got.body.busy) return got.body;
    await page.waitForTimeout(3000);
  }
  return null;
};

// 1. upload on the page
await page.goto(`${BASE}${home}/modpacks/own`, { waitUntil: 'domcontentloaded' });
await page.waitForSelector('.mci section h3', { timeout: 30000 });
await page.waitForTimeout(1500);
await page.locator('.mci input[type=file]').setInputFiles(`/shots/${real.file}`);
const row = page.locator('.mci li', { hasText: real.file });
let listed = false;
for (let i = 0; i < 40 && !listed; i++) {
  await page.waitForTimeout(1500);
  listed = (await row.count()) > 0;
  if (i === 1) await shot('96-real-uploading');
}
check('a pack chosen on the page is uploaded to the real node and then listed', listed, await text('.mci'));
check('the file is on the server now', (await api(`/minecraft/files?purpose=modpack`)).body?.entries?.some((e) => e.name === real.file));
await shot('96-real-uploaded');

// 2. install it
let before = await outcomePlan();
await page.waitForSelector('.mantine-Modal-content', { timeout: 30000 }); // the page opens the install dialog for the file it just uploaded
await page.waitForTimeout(1200);
check('the install window opens by itself for the uploaded file', (await text('.mantine-Modal-content')).includes(real.file));
check('...with deleting the uploaded file afterwards already ticked', await dialog().getByLabel(/once the pack is installed/).isChecked());
await dialog().getByLabel(/I accept the/).check();
await dialog().getByLabel('Start the server when the install has finished').check();
check('switching to the pack\'s Java is ticked by default', await dialog().getByLabel(/Switch the server to the Java version/).isChecked());
await shot('96-real-dialog');
await dialog().locator('button', { hasText: /install$/i }).last().click();
await page.waitForURL(new RegExp(`${home}$`), { timeout: 30000 });
check('after pressing Install the customer is on the console', page.url().endsWith(home), page.url());
await page.waitForTimeout(7000);
await shot('97-real-installing');
const during = await text();
console.log('     seen during the install:', during.slice(0, 500));

let overview = await waitForOutcome(before);
check('the install goes through', overview?.outcome?.successful === true, overview?.outcome);
check('the pack is recognised (Minecraft 1.20.1, Fabric, Java 17)', overview?.installed?.minecraft === '1.20.1' && overview?.installed?.loader === 'fabric' && overview?.installed?.java === 17, overview?.installed);
for (let i = 0; i < 15 && !/java_17/.test((await api('/minecraft')).body?.current_image ?? ''); i++) await page.waitForTimeout(2000);
check('the server is on the Java 17 image afterwards', /java_17/.test((await api('/minecraft')).body?.current_image ?? ''));

let done = false; // running server's console over the real node's websocket
for (let i = 0; i < 60 && !done; i++) {
  await page.waitForTimeout(3000);
  done = /Done \(\d/.test(await text());
}
check('the console shows the server starting by itself and reaching "Done"', done, (await text()).slice(-600));
await shot('98-real-console');

await page.goto(`${BASE}${home}/modpacks`, { waitUntil: 'domcontentloaded' });
await page.waitForSelector('.mci', { timeout: 30000 });
await page.waitForTimeout(2500);
let body = await text('.mci');
check('the Modpacks page shows the pack as installed, with the mods set aside', body.includes('On this server now') || body.includes('ON THIS SERVER NOW'), body.slice(0, 500));
check('...and no Java warning, since the image was matched', !body.includes('It will most likely not start like that'), body.slice(0, 500));
check('the uploaded file is gone from the server, as ticked', !(await api(`/minecraft/files?purpose=modpack`)).body?.entries?.some((e) => e.name === real.file));
await shot('98-real-installed');

// 3. dead link: server must come out unlocked, reason on the page
before = await outcomePlan();
await page.goto(`${BASE}${home}/modpacks/own`, { waitUntil: 'domcontentloaded' });
await page.waitForSelector('.mci section h3', { timeout: 30000 });
await page.waitForTimeout(1000);
await page.getByLabel('Link to the pack file').fill('https://cdn.modrinth.com/data/does-not-exist/pack.mrpack');
await page.locator('.mci form', { has: page.getByLabel('Link to the pack file') }).locator('button').click();
await page.waitForSelector('.mantine-Modal-content .mci-scroll', { timeout: 30000 });
await page.waitForTimeout(800);
await dialog().locator('button', { hasText: /install$/i }).last().click();
await page.waitForURL(new RegExp(`${home}$`), { timeout: 30000 });
overview = await waitForOutcome(before, 300);
check('the install from a dead link is recorded as not gone through', overview?.outcome?.successful === false, overview?.outcome);
await page.waitForTimeout(4000);
await shot('99-real-after-failure-console');
body = await text();
check('the console ends by saying that nothing was installed', body.includes('Nothing was installed, and the server can be used as before.'), body.slice(-700));
check('a notice tells the customer that it was not installed, and why', /was not installed\. The file is no longer available/.test(body), body.slice(-500));
check('the panel does not lock the server ("failed to install")', !/failed to install/i.test(body), body.slice(0, 400));
await page.goto(`${BASE}${home}/modpacks`, { waitUntil: 'domcontentloaded' });
await page.waitForSelector('.mci', { timeout: 30000 });
await page.waitForTimeout(2500);
body = await text('.mci');
check('the Modpacks page says it did not go through, and why', body.includes('did not go through') && body.includes('Why:'), body.slice(0, 700));
check('the pack installed before is still shown as installed', /Cobblemon/.test(body), body.slice(0, 300));
await shot('99-real-failed');

check('no script errors on the pages', errors.length === 0, errors.slice(0, 5));
console.log(`\n${pass} passed, ${fails.length} failed`);
for (const f of fails) console.log('  FAILED: ' + f);
await browser.close();
process.exit(fails.length ? 1 : 0);
