// Desktop entry point for travelmate's uplink selection. Input: TRM_PLAN (JSON), output: the steps (JSON).
import { plan } from 'travelmate.select';

let o = json(getenv('TRM_PLAN'));

o.stalist = [];
o.ifaces = {};

for (let i, u in o.uplinks) {
	if (!u.enabled)
		continue;

	push(o.stalist, { section: '' + i });
	o.ifaces['' + i] = { device: o.radio, ssid: u.ssid, bssid: u.bssid ?? '' };
}

// a disabled uplink is still known: never autoadd it a second time
for (let i, u in o.uplinks)
	if (!u.enabled)
		o.ifaces['' + i] = { device: o.radio, ssid: u.ssid, bssid: u.bssid ?? '' };

let entries = map(sort(o.results, (a, b) => b.quality - a.quality), (r) => ({
	raw: r.ssid, ssid: '"' + r.ssid + '"', bssid: length(r.bssid) ? uc(r.bssid) : '-',
	quality: r.quality, open: r.open, hidden: !length(r.ssid)
}));

o.scan = () => entries;
print(sprintf('%J', plan(o)) + '\n');
