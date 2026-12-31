// Desktop entry point for travelmate's internet check: prints {net, domain, url} as JSON.
import { MARKER, BODY_MAX, classify } from 'travelmate.net';
import { fetch, captiveurl } from 'travelmate.login';

let raw = fetch(captiveurl, { write_out: '\\n' + MARKER + '%{json}',
	args: [ '--max-filesize', '' + BODY_MAX ] }).body;
let r = classify(raw, captiveurl, true), i = rindex(raw, MARKER), meta = null;

try { meta = json(substr(raw, i + length(MARKER))); } catch (e) { }

// the address rules match: where the redirects ended, else the host found in the page
let url = '' + (meta?.url_effective ?? '');

if (r.net == 'cp' && index(url, '://' + r.domain) < 0)
	url = 'https://' + r.domain + '/';

print(sprintf('%J', { net: r.net, domain: r.domain, url }) + '\n');
