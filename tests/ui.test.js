// The window: the real page and script with a stand-in for the Rust side.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { JSDOM } from 'jsdom';

const read = (f) => readFileSync(new URL('../ui/' + f, import.meta.url), 'utf8');
const EVIL = '<img src=x onerror=alert(1)>';

async function open() {
  const config = {
    trm_enabled: false, trm_captive: true, trm_autoadd: false, trm_proactive: false, trm_netcheck: false,
    trm_eviltwin: false, trm_randomize: false, trm_vpn: false, trm_debug: false, notify: true, trm_mail: false,
    trm_minquality: 35, trm_maxretry: 3, trm_maxwait: 30, trm_maxautoadd: 5, trm_mailreceiver: '',
    trm_captiveurl: '', trm_useragent: '', trm_ssidfilter: [], trm_radio: [], trm_revradio: false,
    trm_timeout: 120, trm_triggerdelay: 0, trm_stdvpniface: '', trm_mailsender: 'a@b', trm_mailtopic: 't', ap_ssid: '', ap_radio: '', services: {}, uplinks: [],
  };
  const calls = [];
  const replies = {
    view: () => ({ addresses: ['en0 192.0.2.2'], unhandled: 'hotel.example', log: [EVIL], plugins: ['meraki', 'generic-click'], can_scan: true, radios: ['wlan0'], conflicts: ['subnet conflict: a and b overlap'] }),
    wifi_qr: () => '<svg xmlns="http://www.w3.org/2000/svg"/>',
    get_config: () => structuredClone(config),
    scan: () => [{ ssid: EVIL, bssid: 'A8:BB:CC:00:00:01', quality: 70, open: true }],
    connect_now: () => 'Online. No welcome page.',
    allow_click_through: () => 'Logged in through the welcome page.',
  };
  const dom = new JSDOM(read('index.html').replace('<script src="app.js"></script>', ''), { runScripts: 'outside-only' });
  const { window } = dom;
  window.__TAURI__ = { core: { invoke: async (name, args) => {
    calls.push([name, structuredClone(args)]);
    return replies[name]?.(args);
  } } };
  window.structuredClone = structuredClone;
  window.setInterval = () => 0;
  window.eval(read('app.js'));
  const settle = () => new Promise((r) => setTimeout(r, 20));
  await settle();
  const $ = (id) => window.document.getElementById(id);
  const click = async (node) => { node.click(); await settle(); };
  const saved = () => calls.filter(([n]) => n === 'save_config').at(-1)?.[1].config;
  return { window, $, click, saved, calls, settle };
}

test('tabs show one section at a time', async () => {
  const { window, $, click } = await open();
  await click(window.document.querySelector('[data-tab=networks]'));
  assert.equal($('networks').hidden, false);
  assert.equal($('home').hidden, true);
});

test('adds, reorders and removes networks', async () => {
  const { window, $, click, saved } = await open();
  for (const name of ['Home', 'Hotel']) {
    $('new-ssid').value = name;
    await click($('add'));
  }
  assert.deepEqual(saved().uplinks.map((u) => u.ssid), ['Home', 'Hotel']);
  await click(window.document.querySelectorAll('#uplinks [title="Higher priority"]')[1]);
  assert.deepEqual(saved().uplinks.map((u) => u.ssid), ['Hotel', 'Home']);
  await click(window.document.querySelector('#uplinks [title="Forget this network"]'));
  assert.deepEqual(saved().uplinks.map((u) => u.ssid), ['Home']);
});

test('text from strangers is never markup', async () => {
  const { window, $, click } = await open();
  await click($('scan'));
  await click($('results').querySelector('button'));
  assert.equal(window.document.querySelectorAll('#results img, #uplinks img, #log img').length, 0);
  assert.ok($('uplinks').textContent.includes(EVIL));
});

test('saves settings with their types', async () => {
  const { $, click, saved } = await open();
  $('trm_autoadd').checked = true;
  $('trm_minquality').value = '50';
  $('trm_ssidfilter').value = 'Chrome*\n\n Printer* ';
  $('services').value = '{"mesh":{"down":["x"],"up":["y"]}}';
  await click($('save'));
  assert.equal(saved().trm_autoadd, true);
  assert.equal(saved().trm_minquality, 50);
  assert.deepEqual(saved().trm_ssidfilter, ['Chrome*', 'Printer*']);
  assert.deepEqual(saved().services.mesh.up, ['y']);
});

test('offers to accept the terms of an unhandled portal', async () => {
  const { $, click, calls } = await open();
  await click($('allow'));
  assert.deepEqual(calls.find(([n]) => n === 'allow_click_through')[1], { host: 'hotel.example' });
});

test('shows conflicts and adapters, and a QR code as an image', async () => {
  const { window, $, click, saved } = await open();
  assert.match($('conflicts').textContent, /subnet conflict/);
  assert.equal($('radios').textContent, 'wlan0');
  $('new-ssid').value = 'Home';
  await click($('add'));
  await click(window.document.querySelector('[title="Let a phone join this network"]'));
  assert.ok($('qr').src.startsWith('data:image/svg+xml'));
  $('trm_radio').value = 'wlan1\nwlan0';
  await click($('save'));
  assert.deepEqual(saved().trm_radio, ['wlan1', 'wlan0']);
});

test('starts the hotspot with the password kept out of the settings', async () => {
  const { $, click, calls, saved } = await open();
  $('ap_ssid').value = 'Travel';
  $('ap_key').value = 'long enough';
  await click($('ap_on'));
  assert.equal(saved().ap_ssid, 'Travel');
  assert.ok(!JSON.stringify(saved()).includes('long enough'));
  assert.deepEqual(calls.find(([n]) => n === 'switch_hotspot')[1], { on: true });
});
