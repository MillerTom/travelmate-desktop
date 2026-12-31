# Third-party code

| What | Where | Licence |
|---|---|---|
| travelmate login plugins, `common.uc`, `net.uc`, helpers in `login.uc` (Dirk Brenken and contributors) | `src-tauri/resources/` | GPL-3.0-or-later |
| `meraki.uc` (from the `travelmate-meraki` branch, not merged upstream) | `src-tauri/resources/plugins/` | GPL-3.0-or-later |
| [ucode](https://github.com/jow-/ucode), built into the installers | `scripts/build-ucode.sh` | ISC |
| MSYS2 runtime, curl, getent and their libraries, in the Windows installer | `scripts/build-ucode-windows.sh` | LGPL-3.0-or-later, curl licence and others |
| [json-c](https://github.com/json-c/json-c), linked into ucode | `scripts/build-ucode.sh` | MIT |

Source commit of the vendored travelmate files: `src-tauri/resources/plugins/SOURCE`.
