// Network names and log lines come from strangers: only ever set them as text.
const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
const el = (tag, props = {}, ...children) => {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
};
const FLAGS = ['trm_enabled', 'trm_captive', 'trm_autoadd', 'trm_proactive', 'trm_netcheck', 'trm_eviltwin',
  'trm_randomize', 'trm_vpn', 'trm_debug', 'trm_revradio', 'notify', 'trm_mail'];
const NUMBERS = ['trm_minquality', 'trm_maxretry', 'trm_maxwait', 'trm_maxautoadd', 'trm_timeout', 'trm_triggerdelay'];
const TEXTS = ['trm_mailreceiver', 'trm_captiveurl', 'trm_useragent', 'trm_stdvpniface', 'trm_mailsender',
  'trm_mailtopic', 'ap_ssid', 'ap_radio'];
let config = null;
let plugins = [];

const say = (text) => { $('status').textContent = text; };
const attempt = async (fn) => { try { await fn(); } catch (e) { say(String(e)); } };
const store = () => attempt(async () => { await invoke('save_config', { config }); say('Saved.'); });

const refresh = () => attempt(async () => {
  const view = await invoke('view');
  plugins = view.plugins;
  $('addresses').textContent = view.addresses.length ? 'Connected: ' + view.addresses.join(', ') : 'Not connected to a network.';
  $('unhandled').hidden = !view.unhandled;
  $('host').textContent = view.unhandled ?? '';
  $('log').textContent = view.log.join('\n');
  $('conflicts').textContent = view.conflicts.join('. ');
  $('radios').textContent = view.radios.join(', ') || 'none';
  $('scan').disabled = !view.can_scan;
  $('noscan').hidden = view.can_scan;
});

function field(up, key, placeholder) {
  const input = el('input', { type: 'text', value: up[key], placeholder });
  input.onchange = () => { up[key] = input.value.trim(); store(); };
  return input;
}

function card(up, i) {
  const enabled = el('input', { type: 'checkbox', checked: up.enabled });
  enabled.onchange = () => { up.enabled = enabled.checked; store(); };
  const move = (by) => {
    const [item] = config.uplinks.splice(i, 1);
    config.uplinks.splice(i + by, 0, item);
    store().then(draw);
  };
  const button = (text, title, onclick, disabled = false) => el('button', { textContent: text, title, onclick, disabled });
  const plugin = el('select', {}, el('option', { value: '', textContent: 'Plugin chosen by welcome page' }),
    ...plugins.map((p) => el('option', { value: p, textContent: p })));
  plugin.value = up.script;
  plugin.onchange = () => { up.script = plugin.value; store(); };
  const password = el('input', { type: 'password', placeholder: 'Wi-Fi password (stored in keychain)' });
  password.onchange = () => attempt(async () => {
    await invoke('save_login', { name: 'wifi:' + up.ssid, user: up.ssid, password: password.value });
    password.value = '';
    say('Password saved.');
  });
  const services = el('input', { type: 'text', value: up.services.join(' '), placeholder: 'Services to stop for the login' });
  services.onchange = () => { up.services = services.value.split(/\s+/).filter(Boolean); store(); };
  const revive = el('input', { type: 'number', min: 0, value: up.revive, title: 'Enable again after this many runs' });
  revive.onchange = () => { up.revive = Number(revive.value) || 0; store(); };
  const hidden = el('input', { type: 'checkbox', checked: up.hidden });
  hidden.onchange = () => { up.hidden = hidden.checked; store(); };
  const qr = button('Show QR code', 'Let a phone join this network', () => attempt(async () => {
    const svg = await invoke('wifi_qr', { ssid: up.ssid });
    // an image cannot run scripts
    $('qr').src = 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(svg);
    $('qr').hidden = false;
  }));
  return el('div', { className: 'net' },
    el('div', { className: 'row' },
      el('label', {}, enabled, ' ' + up.ssid + (up.auto ? ' (added)' : '')),
      button('↑', 'Higher priority', () => move(-1), i === 0),
      button('↓', 'Lower priority', () => move(1), i === config.uplinks.length - 1),
      button('Remove', 'Forget this network', () => { config.uplinks.splice(i, 1); store().then(draw); })),
    el('details', {}, el('summary', { textContent: 'Details' }), password, plugin,
      field(up, 'login', 'Saved login for the plugin'), field(up, 'bssid', 'Only this access point (BSSID)'),
      field(up, 'vpn', 'VPN connection name'), field(up, 'macaddr', 'MAC address to use (Linux)'), services,
      el('label', {}, 'Re-enable after failed attempts, in runs (0 never)', revive),
      el('label', {}, hidden, ' Hidden network'), qr));
}

function draw() {
  $('uplinks').replaceChildren(...config.uplinks.map(card));
}

function add(ssid) {
  if (!ssid || config.uplinks.some((u) => u.ssid === ssid)) return;
  config.uplinks.push({ ssid, bssid: '', enabled: true, script: '', login: '', vpn: '', macaddr: '', services: [], revive: 0, hidden: false, auto: false });
  store().then(draw);
}

async function load() {
  await refresh();
  await attempt(async () => {
    config = await invoke('get_config');
    FLAGS.forEach((k) => { $(k).checked = config[k]; });
    NUMBERS.concat(TEXTS).forEach((k) => { $(k).value = config[k]; });
    $('trm_ssidfilter').value = config.trm_ssidfilter.join('\n');
    $('trm_radio').value = config.trm_radio.join('\n');
    $('services').value = Object.keys(config.services).length ? JSON.stringify(config.services, null, 1) : '';
    draw();
  });
}

document.querySelectorAll('[data-tab]').forEach((tab) => {
  tab.onclick = () => document.querySelectorAll('[data-tab]').forEach((other) => {
    other.setAttribute('aria-selected', String(other === tab));
    $(other.dataset.tab).hidden = other !== tab;
  });
});
$('go').onclick = async () => {
  $('go').disabled = true;
  say('Checking…');
  await attempt(async () => say(await invoke('connect_now')));
  $('go').disabled = false;
  await load();
};
$('allow').onclick = async () => {
  $('allow').disabled = true;
  await attempt(async () => say(await invoke('allow_click_through', { host: $('host').textContent })));
  $('allow').disabled = false;
  refresh();
};
$('add').onclick = () => { add($('new-ssid').value.trim()); $('new-ssid').value = ''; };
$('scan').onclick = () => attempt(async () => {
  say('Scanning…');
  const found = await invoke('scan');
  say(`${found.length} access points.`);
  $('results').replaceChildren(...found.filter((n) => n.ssid).map((n) => el('div', { className: 'net row' },
    el('span', { textContent: `${n.ssid}  ${n.quality}%  ${n.open ? 'open' : 'secured'}` }),
    el('button', { textContent: 'Add', onclick: () => add(n.ssid) }))));
});
$('trm_enabled').onchange = () => { config.trm_enabled = $('trm_enabled').checked; store(); };
$('save').onclick = () => attempt(async () => {
  FLAGS.forEach((k) => { config[k] = $(k).checked; });
  NUMBERS.forEach((k) => { config[k] = Number($(k).value) || 0; });
  TEXTS.forEach((k) => { config[k] = $(k).value.trim(); });
  config.trm_ssidfilter = $('trm_ssidfilter').value.split('\n').map((s) => s.trim()).filter(Boolean);
  config.trm_radio = $('trm_radio').value.split('\n').map((s) => s.trim()).filter(Boolean);
  config.services = JSON.parse($('services').value || '{}');
  await store();
});
$('ap_on').onclick = () => attempt(async () => {
  config.ap_ssid = $('ap_ssid').value.trim();
  config.ap_radio = $('ap_radio').value.trim();
  await invoke('save_config', { config });
  if ($('ap_key').value) {
    await invoke('save_login', { name: 'wifi:' + config.ap_ssid, user: config.ap_ssid, password: $('ap_key').value });
    $('ap_key').value = '';
  }
  await invoke('switch_hotspot', { on: true });
  say('Hotspot started.');
});
$('ap_off').onclick = () => attempt(async () => { await invoke('switch_hotspot', { on: false }); say('Hotspot stopped.'); });
$('login').onsubmit = (ev) => {
  ev.preventDefault();
  attempt(async () => {
    await invoke('save_login', { name: $('name').value, user: $('user').value, password: $('password').value });
    $('password').value = '';
    say('Login saved.');
  });
};
load();
setInterval(refresh, 10000);
