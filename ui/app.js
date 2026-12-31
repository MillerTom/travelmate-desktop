const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
const refresh = async () => { $('log').textContent = (await invoke('recent_log')).join('\n'); };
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
