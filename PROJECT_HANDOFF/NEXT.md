# Next

Ordered task list.

1. User runs the apt install command for `libgtk-4-dev`, `libadwaita-1-dev`, `gettext`, `librsvg2-bin` and the other missing tools.
2. User gives feedback on the app icon renders (16, 48, 256 px).
3. Build `ittai-ui`: theme manager (system/light/dark via AdwStyleManager, accent color, glass mode, reduced motion) and widgets (Card, ToolCard, SectionHeader, SearchEntry, Toast, EmptyState, CapabilityNotice, PrimaryButton, ToggleRow, IconTile).
4. Build `apps/ittai-dashboard`: AdwApplication, sidebar pages (Home, All Tools, Plugin Store, Installed Plugins, Favorites, Recent Activity, Settings), empty states, live theme and glass switching with persistence, brand header, icon in window and shell.
5. Run `scripts/extract-strings.sh`, generate `po/ittai.pot` and test a translation compile.
6. Launch the dashboard on Wayland and X11, check light, dark, system and all glass modes, take screenshots of both themes.
7. Run fmt, clippy and tests; update `PROJECT_HANDOFF`; commit.
8. Later: define plugin SDK contract, platform tool detection, first tool pack, Flatpak packaging.
