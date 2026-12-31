const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
const refresh = async () => {
  const view = await invoke('view');
  $('network').textContent = view.networks.length ? 'Connected: ' + view.networks.join(', ') : 'Not connected to a network.';
  $('unhandled').hidden = !view.unhandled;
  $('host').textContent = view.unhandled ?? '';
  $('log').textContent = (await invoke('recent_log')).join('\n');
};
$('allow').onclick = async () => {
  $('allow').disabled = true;
  try { $('status').textContent = await invoke('allow_click_through', { host: $('host').textContent }); }
  catch (e) { $('status').textContent = String(e); }
  $('allow').disabled = false;
  refresh();
};
$('go').onclick = async () => {
  $('go').disabled = true;
  $('status').textContent = 'Checking…';
  try { $('status').textContent = await invoke('connect_now'); }
  catch (e) { $('status').textContent = String(e); }
  $('go').disabled = false;
  refresh();
};
$('login').onsubmit = async (ev) => {
  ev.preventDefault();
  try {
    await invoke('save_login', { name: $('name').value, user: $('user').value, password: $('password').value });
    $('password').value = '';
    $('status').textContent = 'Login saved.';
  } catch (e) { $('status').textContent = String(e); }
};
refresh();
setInterval(refresh, 10000);
