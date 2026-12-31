#!/usr/bin/ucode
// captive portal auto-login script for cisco meraki click-through splash pages
// (hosted on *.network-auth.com, a single 'continue to the internet' button)
// Copyright (c) 2026 blind-dev <info@zeta-reticuli.ai>
// This is free software, licensed under the GNU General Public License v3.

import { unlink } from 'fs';
import { fetch, captiveurl } from 'travelmate.login';

// the probe without following redirects: '<http code> <redirect url>'
function probe() {
	let r = fetch(captiveurl, { follow: false, write_out: '%{response_code} %{redirect_url}',
		args: [ '--output', '/dev/null' ] });

	return (r.rc == 0) ? split(trim(r.body ?? ''), ' ', 2) : null;
}

// the splash page is where the portal redirects the probe to, the grant url
// is dynamic and must be taken from that page, never hardcoded
let p = probe();
let splash = p?.[1] ?? '';
let base = match(splash, /^https:\/\/([a-z0-9-]+\.)*network-auth\.com\/splash\/[^\/?#]+\//i)?.[0];

if (!base)
	exit(1);

let jar = getenv('TRM_STATE') + '/meraki.cookie';
let page = fetch(splash, { args: [ '--cookie-jar', jar ] });

// the continue button links to '<splash>/grant?continue_url=...', html encoded
let grant = match(page.body ?? '', /href="([^"]*\/grant\?[^"]*)"/i)?.[1] ?? '';

grant = replace(grant, /&#x([0-9a-f]+);/gi, (m, h) => chr(hex(h)));
grant = replace(grant, /&#([0-9]+);/g, (m, d) => chr(+d));
grant = replace(grant, /&amp;/gi, '&');

// only a grant url of the same splash page, not one of a spoofed hotspot
if (page.rc != 0 || index(lc(grant), lc(base) + 'grant?') != 0) {
	unlink(jar);
	exit(2);
}

let r = fetch(grant, { args: [ '--cookie', jar, '--cookie-jar', jar, '--output', '/dev/null' ] });

unlink(jar);

if (r.rc != 0)
	exit(255);

// success only if the probe is no longer redirected
p = probe();

exit((p != null && match(p[0], /^2[0-9][0-9]$/) && !length(p[1])) ? 0 : 255);
