# Tool status

| Tool id | Pack | Status | Tests | Platform notes |
|---|---|---|---|---|
| about | core | Working sample | 3 unit tests in `tools/core/src/about.rs`; pack index and launch tests | System, icon `star`, pack tier, no file arguments. Launches from dashboard as its own process and exits 0 on window close. |

## External tools on this machine

Last checked: 2026-12-18 on Ubuntu 26.04.1, GNOME on Wayland (`ittai doctor`).

| External tool | Found | Note |
|---|---|---|
| tesseract | yes | /usr/bin/tesseract, languages eng, osd |
| qpdf | yes | /usr/bin/qpdf |
| gs | yes | /usr/bin/gs |
| pdftoppm | yes | /usr/bin/pdftoppm |
| ffmpeg | yes | /usr/bin/ffmpeg |
| bwrap | yes | /usr/bin/bwrap |
| wl-clipboard | no | `sudo apt install -y wl-clipboard` |
| xclip | no | clipboard X11 option needs xclip or xsel |
| flatpak | yes | /usr/bin/flatpak |
| flatpak-builder | yes | /usr/bin/flatpak-builder |
| mold | yes | /usr/bin/mold |
| sccache | yes | /usr/bin/sccache |
