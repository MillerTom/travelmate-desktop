// Desktop (macOS, Linux) stand-in for travelmate's src/login.uc, which needs uci and ubus.
// Curl arguments still come from the unchanged upstream common.uc (defaults).
import { global as cfg_global, fetch_args, capture, have } from 'travelmate.common';
import { hostname } from 'travelmate.net';

// the app hands over the user's travelmate options as JSON
const cfg = cfg_global({ get_all: () => json(getenv('TRM_CFG') || '{}') });

export const captiveurl = cfg.trm_captiveurl;
export const useragent = cfg.trm_useragent;

export function fetch(url, opts) {
	let a = fetch_args(cfg, getenv('TRM_DEVICE') ?? '');

	if (opts?.follow === false)
		a = filter(a, (x) => x != '--location');

	let argv = [ 'curl', ...a, '--user-agent', useragent ];

	if (opts?.write_out != null)
		push(argv, '--write-out', opts.write_out);

	push(argv, ...(opts?.args ?? []), '--url', '' + url);

	let r = capture(argv);

	return { rc: r.rc, body: r.out };
};

// resolve through the system resolver: getent on Linux, dscacheutil on macOS
export function lookup(domain) {
	if (!hostname(domain))
		return false;
	if (have('getent'))
		return capture([ 'getent', 'ahosts', domain ]).rc == 0;
	return match(capture([ 'dscacheutil', '-q', 'host', '-a', 'name', domain ]).out, /ip(v6)?_address:/) != null;
};

// true if url is an https url on host (the login post of a script must not
// go to a host taken from a page of a spoofed hotspot)
export function https_on(url, host) {
	return index(lc('' + url), 'https://' + lc(host) + '/') == 0;
};

// percent-encode everything but unreserved characters, a blank as %20
export function urlencode(s) {
	let out = '';

	for (let i = 0; i < length(s); i++) {
		let c = substr(s, i, 1);

		out += match(c, /^[a-zA-Z0-9.~_-]$/) ? c : sprintf('%%%02X', ord(s, i));
	}

	return out;
};

// per line the text between the first opening and the last closing tag,
// tags matched case-insensitively, all hits joined
export function between(text, open, close) {
	let out = '';

	open = lc(open);
	close = lc(close);

	for (let l in split(text ?? '', '\n')) {
		let ll = lc(l), a = index(ll, open), b = rindex(ll, close);

		if (a >= 0 && b >= a + length(open))
			out += substr(l, a + length(open), b - a - length(open));
	}

	return out;
};
