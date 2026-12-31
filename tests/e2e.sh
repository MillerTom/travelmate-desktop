#!/bin/sh
# shellcheck disable=SC2016,SC2034,SC2097,SC2098 # fakes are written literally; run() passes T to the child
# End-to-end tests of `travelmate-desktop --check` with a fake network. Usage: tests/e2e.sh <debug binary>
BIN=${1:?usage: e2e.sh path/to/travelmate-desktop}
R=$(cd "$(dirname "$0")/.." && pwd)/src-tauri/resources
T=$(mktemp -d) || exit 1
trap 'rm -rf "$T"' EXIT
mkdir "$T/state" "$T/bin"
cat > "$T/bin/curl" <<'X'
#!/bin/sh
for a; do url=$a; done
echo "$*" >> "$T/args"
case "$MODE" in
meraki|spoof|still|splasherror) portal=https://n1.network-auth.com/splash/abc/?mauth=x ;;
telekom*) portal=https://hotspot.t-mobile.net/wlan ;;
vodafone) portal='https://hotspot.vodafone.de/portal?sid=abc' ;;
wifibahn) portal=https://wifi.bahn.de/ ;;
other) portal=http://hotel.example/login ;;
*) portal= ;;
esac
case "$url" in
*detectportal*)
	[ "$MODE" = down ] && exit 7
	if [ "$MODE" = deadwifi ]; then case "$*" in *"--interface en1"*) exit 7 ;; esac; fi
	[ -f "$T/granted" ] && portal=
	case "$*" in
	*response_code*) if [ -n "$portal" ]; then printf '302 %s' "$portal"; else printf '200 '; fi ;;
	*redirect_url*) printf %s "$portal" ;;
	*) h=hotspot.t-mobile.net; [ "$MODE" = telekom-spoof ] && h=evil.example
	   printf '<loginurl>https://%s/login?a=1</loginurl>' "$h" ;;
	esac ;;
*/grant\?*) [ "$MODE" = still ] || : > "$T/granted" ;;
*network-auth.com*)
	[ "$MODE" = splasherror ] && exit 22
	h=https://n1.network-auth.com/splash/abc/; [ "$MODE" = spoof ] && h=https://evil.example/
	printf '<a href="%sgrant?continue_url=x&amp;a=1">Continue</a>' "$h" ;;
*hotspot.t-mobile.net/login*) printf '<logoffurl>https://x</logoffurl>' ;;
*api/v4/session*) printf '{"session":"s1","loginProfiles":[{"id":4}]}' ;;
*api/v4/login*) printf '{"success":true}' ;;
*/cna/logon) printf '{"result":"success"}' ;;
esac
X
printf '#!/bin/sh\necho "  interface: ${IFACE:-en0}"\n' > "$T/bin/route"
printf '#!/bin/sh\nprintf "Hardware Port: Wi-Fi\\nDevice: en1\\n"\n' > "$T/bin/networksetup"
printf '#!/bin/sh\necho "ip_address: 192.0.2.1"\n' > "$T/bin/dscacheutil"
cat > "$T/bin/security" <<'X'
#!/bin/sh
case "$*" in *-w*) echo 'p&ss' ;; *) echo '    "acct"<blob>="alice"' ;; esac
X

printf '#!/bin/sh\necho "default via 192.0.2.254 dev ${IFACE:-en0}"\n' > "$T/bin/ip"
printf '#!/bin/sh\necho "en1:wifi:connected"\n' > "$T/bin/nmcli"
printf '#!/bin/sh\nexit 0\n' > "$T/bin/getent"
chmod +x "$T"/bin/*

fail=0
check() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected $2, got $3"; fail=1; fi; }
run() {
	rm -f "$T/granted" "$T/args"
	out=$(T=$T MODE=$1 TRM_PATH="$T/bin:/usr/bin:/bin" TRM_RESOURCES="$R" TRM_STATE_DIR="$T/state" \
		TRM_RULES="$R/portals.conf" TRM_FAKE_LOGIN='alice:p&ss' "$BIN" --check)
	rc=$?
}
has() { grep -q -- "$1" "$T/args" && echo yes || echo no; }

for c in online:Online other:NoPlugin meraki:LoggedIn spoof:Failed splasherror:Failed still:Failed down:CheckFailed \
	telekom:LoggedIn telekom-spoof:Failed vodafone:LoggedIn wifibahn:LoggedIn; do
	run "${c%:*}"; check "${c%:*}" "${c#*:}" "$out"
done
# the Windows build's Rust port of meraki.uc must behave like the plugin
export TRM_NATIVE=1
for c in online:Online other:NoPlugin meraki:LoggedIn spoof:Failed splasherror:Failed still:Failed down:CheckFailed \
	telekom:NoPlugin; do
	run "${c%:*}"; check "native ${c%:*}" "${c#*:}" "$out"
done
unset TRM_NATIVE
run deadwifi; check "a dead interface does not hide a working one" Online "$out"
run telekom; check "sends the saved login, encoded" yes "$(has 'UserName=alice&Password=p%26ss')"
run telekom-spoof; check "no password to a spoofed host" no "$(has 'p%26ss')"
export IFACE=en0; run online
check "checks Wi-Fi" yes "$(has '--interface en1')"
check "also checks the default route" yes "$(has '--interface en0')"
export IFACE=utun3; run online
check "skips a VPN route" no "$(has '--interface utun3')"
exit $fail
