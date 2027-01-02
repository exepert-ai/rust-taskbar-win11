<p align="center"><img src="assets/rust-taskbar-logo.svg" alt="" width="128"></p>

<h1 align="center">Rust Taskbar for Windows 11</h1>

<p align="center"><b>A taskbar and Start menu for Windows 10 and 11, written in Rust.</b><br>Pinned groups in coloured cards, your own fonts and icon sizes, a Start11-style list of recently installed apps, and a Start that keeps up with a 180 Hz screen. Built on <a href="https://github.com/Lemxy/WinRust">WinRust</a>.</p>

<p align="center">
  <a href="https://github.com/exepert-ai/rust-taskbar-win11/commits/main"><img src="https://img.shields.io/github/last-commit/exepert-ai/rust-taskbar-win11?style=for-the-badge&logo=github&label=last%20commit&color=B7410E" alt="Last commit"></a>
  <a href="https://github.com/Lemxy/WinRust"><img src="https://img.shields.io/badge/based%20on-WinRust-0078D4?style=for-the-badge&logo=github" alt="Based on WinRust"></a>
</p>
<p align="center">
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078D4?style=flat-square" alt="Windows 10 | 11 x64">
  <img src="https://img.shields.io/badge/made%20with-Rust-B7410E?style=flat-square&logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/no-.NET%20%C2%B7%20Electron-6E5494?style=flat-square" alt="No .NET, no Electron">
  <img src="https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-555?style=flat-square" alt="License">
</p>

<p align="center">
  <a href="https://exepert-ai.github.io/exepert-rust-manager/"><b>Website and roadmap</b></a> ·
  <a href="#features">Features</a> ·
  <a href="#start-in-each-style">Styles</a> ·
  <a href="#build-and-install">Build and install</a> ·
  <a href="#winrust-underneath">WinRust underneath</a> ·
  <a href="#credits-and-licence">Credits</a>
</p>

> [!NOTE]
> **Rust Taskbar for Windows 11** (`rust-taskbar-win11`) is EXEPERT AI's copy of [WinRust](https://github.com/Lemxy/WinRust) by Lemxy and its contributors, with the taskbar and Start changes below on top. It is not the official WinRust and has no releases of its own: [build it from source](#build-and-install). WinRust's own releases do not include these changes.

![Start with pinned groups in coloured cards, their headings above them, and Recently installed in a column at the left](docs/screenshots/start.webp)

<p align="center"><sub>Start: pinned groups in coloured cards with their headings above them, tiles in four sizes, and the app list in a column with <b>Recently installed</b> at the top. Every screenshot here is a demo setup.</sub></p>

> [!WARNING]
> **Read this first.** Like WinRust, this turns off Windows Search, hides the Windows taskbar and can turn off Explorer as the shell. Nothing is code-signed, so SmartScreen will warn you. The installer tries to create a restore point first (Windows makes one only with System Protection on, at most once in 24 hours); try it on a spare machine or a VM first.

## Features

### Pinned groups as sections

- Pinned Groups (from [Lemxy/WinRust#669](https://github.com/Lemxy/WinRust/pull/669) by theguy000) are shown as sections: each group is a card with its heading, and the cards are laid out in columns so no space is left empty.
- Drag apps between groups (drop anywhere on a group's card) and drag whole groups to reorder them. Click a heading to fold or open its group.
- Four tile sizes: **Small**, **Medium**, **Wide** and **Large** (right-click a tile). Pinned apps can be renamed.
- The heading sits **inside the card** or **above it**, as in Start11.

| Heading inside the card | Heading above the card |
|---|---|
| ![Group headings inside their cards](docs/screenshots/heads-inside.webp) | ![Group headings above their cards](docs/screenshots/heads-above.webp) |

<p align="center"><img src="docs/screenshots/fold.webp" alt="A group folds and opens again; the groups below move into the space" width="620"><br><sub>A group folds and opens again, and the cards around it move into the space.</sub></p>

### Start's own right-click menu

- Right-click an app, a group's heading or the empty space for a menu drawn in Start's own colours and fonts, with icons and submenus.
- **An app:** Open, Run as administrator, Open file location, Pin to or Remove from Start, **Move to group** (each group with its colour, and Out of the group), Pin to group, Resize and Rename.
- **A heading:** Collapse or Expand, Collapse all, Expand all, Rename group, and Colour (the palette's swatches, Theme colour, Custom colour).
- **The empty space:** Collapse all, Expand all, All apps list, Icons on tiles, and Start settings.
- **Keyboard:** Shift+F10 or the menu key opens it for the selected app; arrows, Enter and Esc work in it.

<p align="center"><img src="docs/screenshots/start-menu.webp" alt="Start's right-click menu on Microsoft Edge, with Move to group open: each group with its colour dot, the current one checked" width="620"></p>

### Search: apps, files, folders and the text inside them

- Typing in Start finds **apps, files and folders** on every NTFS drive, and **documents by the words inside them**. The **Best match** comes first, then a section each for Apps, Files, Folders and Inside files, each with "Show more".
- **Files and folders** come from WinRust's own index (`rs.exe --serve`, one service per drive). It reads each drive's MFT directly: names, folders, sizes and modified dates. The USN journal then keeps it current, so new, renamed, grown and deleted files show within a second.
- **Text inside documents** (PDF, Office, text files) comes from Windows Search's own index, when it is on.
- **Precise:**
  - Every typed word must match.
  - Whole names come first, then name starts, word starts and initials ("vsc" finds Visual Studio Code).
  - One- and two-letter words only count at a word start, so "ic" no longer finds "music".
  - Words that appear side by side in the typed order rank first, and whole words beat the start of a longer one.
  - Your own folders (Desktop, Documents, Downloads, OneDrive) come before AppData, Program Files and tool folders like `node_modules`, `.git` or `target`.
  - Files you open from search come first next time.
- **Each row:** the icon, the name with your words tinted, and its folder, size and date.
- **Keys:**
  - Enter opens and Ctrl+Enter opens the folder with the file selected.
  - Tab jumps to the next section.
  - Right-click (or Shift+F10) gives Open, Open file location, Copy path, Pin to Start and Properties.
- **Fast:** a C: drive with 16 million files is scanned in about 23 s once. After that its saved index loads in under a second, and a search takes 30–90 ms.

| Type | Finds |
|---|---|
| `tax 2025` | every word, best matches first |
| `"exact words"` · `-word` · `a\|b` · `*.pdf` | a phrase · without a word · either · a whole-name pattern |
| `ext:pdf;docx` · `kind:doc` (pic, video, audio, archive, code, app, font, 3d) | by extension or kind |
| `file:` · `folder:` | only files, only folders |
| `in:downloads` (documents, desktop, pictures, videos, music, home) · `C:\Projects\` | under a folder |
| `projects\readme` | a name under a folder whose name matches |
| `size:>100mb` · `size:10mb..1gb` · `size:huge` | by size |
| `dm:today` · `dm:week` · `dm:7d` · `dm:2026-11` · `dm:2025..2026` | by modified date |
| `sort:new` · `sort:big` · `sort:name` | in that order |
| `content:"two words"` | inside documents (Windows Search) |

The same language works in the Alt+Space search card and in `rs <words>`. Both search options can be turned off in Bar settings › Start: **Files in search** and **Text inside files**.

### Notifications under the clock

- The clock's flyout lists **every notification** as a card: the app's icon, its name and how long ago ("1 min", "Yesterday"), the title in bold and two lines of text, with **˅** for the rest. The **×** shows when you point at a card.
- **Grouped by app:** an app with several is a stack with a count; a click opens it into the app's cards, with Show less and a × for all of them.
- **A click opens the app** that sent it, as in Windows. Right-click for Open, Copy text, Dismiss, Dismiss all from the app, **Turn off notifications for the app** (with Undo) and Notification settings.
- **Keys:** ↓ from the reminder field into the list, Enter opens, Delete dismisses, → and ← open and close a stack, Shift+F10 for the menu, Esc lets go.
- The list scrolls under its header, dismissed cards slide away and the others glide up. A day without reminders gives their space to the list.
- **A count on the clock** shows how many came that you have not looked at, as Windows' own taskbar did. Bar settings › Notifications › **Count on the clock** turns it off.
- The bar reads Windows' list only when Windows notes a new notification (a registry value it writes), so it costs nothing while you wait.

<p align="center"><img src="docs/screenshots/notifications.webp" alt="The clock's notifications: Mail's three in a stack with a count, Calendar, Teams' two, Photos; next to it Mail's stack open, with its right-click menu: Open Mail, Copy text, Dismiss, Dismiss all from Mail, Turn off notifications for Mail, Notification settings" width="680"><br><sub>Made-up notifications: stacks by app, and an open stack with its menu.</sub></p>

### Recently installed, in a column

- **All apps list:** below the pins, on its own page behind "All apps", or **a column at the left**, like Start11.
- In the column, **Recently installed** comes first: what was installed in the last 14 days, newest first, each with a dot. Then every app from A to Z, with its folders. The column scrolls on its own, beside the pins.
- Recently installed can be turned off in Bar settings.

### Colours for the cards

- A colour for **each group** (right-click its heading → Colour), one of **12 palettes** (Neon, Pastel, Ocean, Sunset, Forest, Synthwave, Nord, Dracula, Catppuccin, Gruvbox, Tokyo Night, Mono), or **one colour for every card**.
- How strongly the cards are tinted (subtle, medium or bold), and what else takes the colour: the heading, the edge, a stripe.
- Headings stay readable: a colour too close to its card is lightened or darkened to a 4.5:1 contrast.
- **A colour picker:** a saturation square and hue slider, Hex, RGB and HSL fields, a screen eyedropper with a magnifier, swatches and your recent colours.
- **RGB lighting** around the cards: a wave, breathing or a colour cycle, at three speeds.

| A palette (Synthwave), bold | One colour for every card |
|---|---|
| ![Group cards coloured from the Synthwave palette](docs/screenshots/colors-synthwave.webp) | ![Every group card in one teal colour](docs/screenshots/colors-one.webp) |

| The colour picker | RGB lighting |
|---|---|
| ![The colour picker: a saturation square, a hue slider, Hex, RGB and HSL fields, swatches](docs/screenshots/color-picker.webp) | ![RGB lighting running around the group cards](docs/screenshots/rgb-lighting.webp) |

### Fonts

- Three fonts of your choice: **group headings**, **app names**, and **the rest of Start's text** (the search box, letters, the footer).
- **The font picker** lists every font on the PC, each shown in its own face, with the most readable ones first. Search, a size from 9 to 28 and Regular, Semibold or Bold, a live preview, and **Theme font** to go back to the style's own.

<p align="center"><img src="docs/screenshots/font-picker.webp" alt="The font picker: a search box, every font in its own face, size, weight and a preview" width="380"></p>

| Headings and app names in Georgia | The same in Cascadia Code |
|---|---|
| ![Start with its headings and app names in Georgia](docs/screenshots/fonts-serif.webp) | ![Start with its headings and app names in Cascadia Code](docs/screenshots/fonts-mono.webp) |

### Icon sizes

- **Icons on tiles:** Small 24, Normal 32, Large 40, Extra large 48 or Huge 64 px. Icons are loaded at that size, so they stay sharp, and tiles grow to fit them.

| Small · 24 px | Huge · 64 px |
|---|---|
| ![Pinned tiles with 24 px icons](docs/screenshots/icons-small.webp) | ![Pinned tiles with 64 px icons](docs/screenshots/icons-huge.webp) |

### Size Start with the mouse

- Drag Start's top or side edge, or its corner, to make it as big as you like; **Ctrl+arrow keys** do the same from the keyboard.
- With **Auto** tile columns, more columns appear as Start gets wider.

### Fast at any refresh rate

- Start draws on the display's own frame clock, so it animates at whatever your monitor runs at: 60, 144, 180 or 240 Hz.
- A frame of a full Start takes **about 3–4 ms; it took 10** (mean 10.2 → 3.3 ms, 95th percentile 13.0 → 4.1 ms, measured with `topbar --bench start`).
- Folding, hovering and fading ease out, and RGB lighting redraws only the lights.

### Bar settings

- **Search** every setting as you type, from a box at the top of the sidebar: it knows other words for things and forgives typos.
- **Resize the sidebar** by dragging its edge, and open the window full screen.
- The Mod store banner at the top of Start is hidden unless you turn it on.
- **Defaults for a new install** (and for Reset): app buttons on the left like Windows 10, the Start button on its own in the corner, the touch keyboard button on, and the wide running-app mark. Each one can be changed in Bar settings.

![Bar settings searched for "start": 36 settings match, from the Start button to tile columns, width, height and group cards](docs/screenshots/settings-search.webp)

### Settings profiles

- **Bar settings › Profiles** keeps your settings under a name ("Home", "Work") and applies one with a click; the bar starts again with them.
- **Export to a file** and **Import from a file** take them to another PC. A profile holds every WinRust setting: the bar, Start with its groups, names, sizes and colours, the bar's pinned apps, looks and saved looks, language, the search card, the file manager, Task Manager and mods. Paths to your user folders and Program Files are adjusted to the new PC, so pinned apps find their programs there.
- **Set up a new PC the same way:** put the `.winrust-profile` file next to `plugin-launcher.exe`. The installer's first page shows it, ticked, and writes those settings before it installs anything. From a terminal: `plugin-launcher install all --yes --profile Home.winrust-profile`.
- Use counts, histories, reminders, window places and the monitor layout stay on each PC. Every import first keeps the settings it replaces in `%APPDATA%\WinRust\profile-backups` (the last five).
- Mods run programs, so a profile's mods are added only when you agree (in Bar settings) or pass `--with-mods`.

### Screenshots with Start open

- **PrtSc and your screenshot app's keys work while Start or Bar settings is open**, and the shot shows Start. The bar runs as administrator, and Windows hides keys pressed in an administrator window from other apps' hotkeys; the bar now hands those keys to the desktop and keeps Start on screen until the capture is done.
- **Rustshot's hotkeys are found by themselves** (from `%APPDATA%\rustshot\config.toml`). Add any other app's key in Bar settings › Windows and notifications › **Add a key…**, then press it (F7, Ctrl+Shift+X…). They are kept in `%APPDATA%\topbar-capture-keys.txt`, one a line.

### Music card

The volume panel's player shows what plays in any app that reports to Windows' media controls (Spotify, Sonora, a browser):

- **The cover** of the song, and the card takes a soft tint from it.
- **A progress bar** with the elapsed time and the song's length: click or drag it to jump in the song (when the player allows it).
- **The player's name**: click the cover or the title to bring that player to the front.
- **More than one player** (Sonora and Spotify both open): arrows beside the name switch which one the card, and the Dynamic Island, control.

### Power, other monitors and Windows Settings

- **Sleep** and **Hibernate** next to Restart and Shut down, and Hibernate in Start's footer.
- **Portrait and narrow monitors** get readable bars: the buttons that do not fit go behind a **›** menu. Side monitors' work areas are put back when they drift.
- **Win+I** can open Windows' own Settings, and WinRust Settings links to the same page there.

## Start in each style

The style picked in Bar settings → Theme changes Start too:

| Windows 11 Dark | Ruby |
|---|---|
| ![Start in the Windows 11 Dark style](docs/screenshots/style-win11-dark.webp) | ![Start in the Ruby style](docs/screenshots/style-ruby.webp) |
| **Terminal** | **White road** |
| ![Start in the Terminal style](docs/screenshots/style-terminal.webp) | ![Start in the White road style](docs/screenshots/style-road.webp) |

## Build and install

Needs Windows 10 or 11 x64 and Rust stable (1.88 or later) with the MSVC toolchain.

```powershell
git clone https://github.com/exepert-ai/rust-taskbar-win11
cd rust-taskbar-win11
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
```

1. Run the result, `target\release\plugin-launcher.exe`, as administrator. It is WinRust's installer with this repository's programs inside.
2. Pick **Express** or **Custom** and press **Install** (see [the installer](#the-installer) for what each one does).
3. Later, to rebuild and reinstall only the bar: `scripts\update-plugin.ps1 topbar`.

> [!IMPORTANT]
> The installer also creates WinRust's automatic updates: a `WinRust-update` task that installs **WinRust's own** newer releases, which would put WinRust's programs back in place of this build's. To keep this build, disable that task in Task Scheduler (as administrator: `schtasks /Change /TN WinRust-update /Disable`).

The screenshots on this page are drawn off screen from a demo setup by `scripts\readme-shots.ps1`, so they show none of the PC's own apps.

## WinRust underneath

Everything apart from the changes above is WinRust as Lemxy and its contributors made it: the file manager, file search, Task Manager, Settings and the rest. What follows is WinRust's own documentation, for this copy.

### Why WinRust

<table>
<tr>
<td width="33%" valign="top">⚡ <b>Fast</b><br>A folder window opens in 60 ms instead of 420 ms, a search over the whole C: drive takes 45 ms (<a href="#benchmark">measurements</a>).</td>
<td width="33%" valign="top">🪶 <b>Light</b><br>The whole shell takes 46 MB of memory, explorer.exe took 366 MB.</td>
<td width="33%" valign="top">🦀 <b>Native</b><br>Small Win32 programs: no .NET, no Electron.</td>
</tr>
<tr>
<td width="33%" valign="top">↩️ <b>Reversible</b><br>Every value is saved before it is changed and put back on uninstall. One button removes everything.</td>
<td width="33%" valign="top">🎨 <b>Yours</b><br>Eight styles (Ruby, Terminal, Floating dock, Windows 98 and more), any colour, the bar on any edge, 12 languages.</td>
<td width="33%" valign="top">💬 <b>Together</b><br>Help, ideas and setups in English and Russian on <a href="https://discord.gg/5H4r7kBsxP">Discord</a>.</td>
</tr>
</table>

### See it

![The WinRust bar with its settings menu, Ruby theme](docs/screenshots/taskbar.webp)

| Run (Win+R) | File manager |
|---|---|
| ![Run box with recent commands](docs/screenshots/run.webp) | ![rust-explorer, Ruby theme](docs/screenshots/explorer.webp) |

**Task Manager** (Russian UI)

![Task Manager](docs/screenshots/task-manager.webp)

### The installer

These are WinRust's steps for its own `WinRust.exe`; the installer you [build from this repository](#build-and-install) works the same way, with this copy's programs inside.

1. Download `WinRust.exe` from [WinRust's latest release](https://github.com/Lemxy/WinRust/releases/latest) (Windows 10/11, x64), or build this repository's.
2. Run it as administrator.
3. Pick **Express (recommended)** and press **Install**: search, Task Manager, the bar, Settings, disk analysis and the photo viewer, nothing removed and Explorer left in place. Or pick **Custom (advanced)** to tick the components yourself, including `rust-explorer` (replaces the Windows Explorer shell; also the **Replace Explorer** switch behind the gear on the topbar row) and the extras. They are installed in the right order; one that fails or is skipped does not stop the others, and the last page lists each component with its result.

**Try first:** with nothing installed, the first page has **Try for 15 minutes without installing**: the bar, Start and quick settings run from a temporary folder, then close and the Windows taskbar comes back. Nothing is installed.


**Safe Mode** installs WinRust Settings, WinRust Disk and Photo Viewer while leaving Windows Search, Task Manager and Explorer alone. When all three tools are installed, it updates only those tools. It leaves existing WinRust components installed, including any replacements you chose earlier. Use **Custom** if you want to remove an existing replacement.

Windows Search is optional: on a stripped Windows (for example a debloated LTSC image without the Windows Search service) that step is skipped with a warning instead of failing the install.

To keep Windows' own search on next to this one (Explorer and Outlook search, and `content:` in Start, need it), turn on **Keep Windows Search on** behind the gear on the `rust-search` row of the **Custom** page. It can be switched at any time, and an update keeps the choice.

If UAC asks for **another administrator's** password, the per-user settings (startup entries, scheduled tasks, PowerShell profile, search permissions) still go to the user who is signed in, not to the administrator you typed. If the installer cannot tell who that is, it stops before changing anything.

**Automatic updates:** after the first install, a `WinRust-update` scheduled task (runs as SYSTEM, no UAC prompt) checks the latest release at boot and once a day. It downloads the new `WinRust.exe` (and any program a release ships on its own), checks each file against a manifest signed with the project's key (a tampered or unsigned release is refused); the new `WinRust.exe` then replaces the installed programs that differ from the ones it carries. Only files that are already installed are replaced. A running program switches to the new version the next time it starts (sign-in or reboot). Log: `%ProgramData%\plugin-launcher\install.log` (`autoupdate:` lines). To turn it off, disable the `WinRust-update` task in Task Scheduler; **Remove WinRust** deletes it.

**Manual update:** download the new `WinRust.exe` from the releases page, run it as administrator and press **Update** on the Express card (it reinstalls what is installed and adds what is missing), or use Custom. An existing `rust-explorer` stays ticked. Your settings and the saved original Windows values stay.

The installer is in English. Its corner holds a language drop-down — English, Русский, 日本語, Português (Brasil), 简体中文, Čeština, Español, Deutsch, Français, Türkçe, 繁體中文, 한국어 (a text without a translation shows in English); the same list sits behind the gear on the bar (**Bar settings → Language**), and rust-settings has it on its Personalization page (**Interface language**). The choice is stored in `%ProgramData%\WinRust\lang.txt` (`en`, `ru`, `ja`, `pt`, `zh`, `cs`, `es`, `de`, `fr`, `tr`, `zh-TW`, `ko`); every running WinRust program switches within a second, no restart needed (a window that builds some texts when it opens, such as menus or column headers, shows those in the new language the next time it opens).

### Antivirus warnings

Some antivirus programs (Kaspersky, ESET, a few engines on VirusTotal) flag `WinRust.exe` or delete one of the programs it unpacks. These are heuristic guesses, not a known malware signature. WinRust looks suspicious to them because:

- the exe is not code-signed yet;
- it carries its programs inside one file and unpacks them while installing;
- it does what a shell replacement has to do: starts its programs at sign-in through scheduled tasks, listens for Win-key shortcuts, stops Explorer and Windows Search.

To check what you downloaded:

- `Get-FileHash WinRust.exe` must match the hash in the same release's `manifest.txt` (signed with the project's key, the auto-updater checks the same file);
- all the source is in this repository, and CI builds and tests every push.

If the installer says a file was removed, your antivirus took it: restore it from quarantine, and please report it to the vendor as a false positive (most have a web form for that).

### Remove

- **Remove WinRust** on the installer's first page undoes everything: Windows Search, the taskbar, Explorer and the services come back.
- Without the installer (for example, antivirus deleted it): **Settings → Apps → Installed apps → WinRust → Uninstall** does the same as Remove WinRust.
- One plugin at a time: `plugin-launcher uninstall <plugin>` (see [Command line](#command-line)).
- **If the screen is left without a taskbar or desktop:** press Ctrl+Alt+Del → Task Manager → Run new task → `explorer.exe`, then run the installer and press Remove WinRust.

On uninstall, `rust-explorer` restores the service startup values and the svchost grouping threshold saved before installation. Services whose startup settings were changed also return to the running or stopped state recorded before the change. Older installs can only restore the values they saved.

### What gets installed

| Plugin | What you get | What it changes in Windows |
|---|---|---|
| **rust-search** | File search over all NTFS drives, Alt+Space. With topbar, Win+R opens its Run mode: history, folder completion (Tab), Ctrl+Shift+Enter runs as administrator. Win+S opens the search too. Instant rows above the files: a calculator (`2+2*2`, Enter copies), Windows tools and settings by name, `kill <name>` ends a program, the commands of your mods. The **mod store** is pinned at the top of Start (or type `mods`): community mods in the WinRust mod language (hotkeys, search commands, timers, reactions to windows / battery / clipboard, widgets on the bar, text expansions; sandboxed, with permissions shown before installing), marked **✓ Checked by a moderator** when reviewed and signed ([make your own](mods/README.md)). To keep folders out of the results, list them in `%APPDATA%\WinRust\search-exclude.txt`, one per line: `D:\Builds` (that folder and everything in it), `W:` (the whole drive) or `node_modules` (files or folders with that name anywhere); the next search uses the file. To stop indexing a drive, disable its `rs-search-<letter>` task in Task Scheduler (admin): reinstalling and updating keep it disabled | Disables the Windows Search service, blocks SearchHost.exe, hides the taskbar search box |
| **rtaskmgr-win32** | Task Manager (Ctrl+Shift+Esc opens it) | `taskmgr.exe` is redirected to it (the system file is untouched). Also installs the **rs-du** disk cleaner. The **Speed** page has opt-in, reversible switches: Game / Work profiles (stop background services, close launchers or sync apps, start them again; while Game is on, background programs that keep a CPU core busy get efficiency mode), clear the memory standby cache (now, or automatically while topbar runs), block the Windows Start menu, widgets and Phone Link processes, one weekly `winget upgrade` instead of third-party updaters, Defender exclusions for build caches and game libraries, faster NTFS (no last-access times, no 8.3 names), an ad-blocking hosts file, less background work (Store apps kept out of the background, no peer-to-peer update sharing, no startup delay), and turning off virtualization-based security / memory integrity (faster games, weaker kernel protection; asks first). **Startup** also lists logon/boot tasks and third-party auto-start services, with how much each slowed the last boots (Windows' own boot log). **What's slow** shows driver time (DPC/interrupts), hung windows, slow disk and boot times. Uninstall turns all of it back |
| **topbar** | A Windows 11-style bar: windows, clock, volume, menus Pop-up notifications without Explorer; Search, Task View and the gear can be hidden; a wide search field, text size and a touch keyboard button. New options: the app row centered; each bar showing only its monitor's windows; previews on click for several windows; PrtSc capturing a region; no Alt+Tab hover or store banner. A click on a notification shows its full text, and the network list has a VPN button. | Hides the stock taskbar. Also installs **reshell** (hotkeys: Win+Ctrl+1/2/3 and Win+\` switch desktops (Win+1..9 open the bar's app buttons), Win+D shows the desktop, Win+I opens Settings, Win+E the file manager; brings the taskbar back if the bar dies), **rs-du**, and a block in your PowerShell profile (`zoxide`, `grep`=rg, `ll`=eza, `cat`=bat; does nothing if they are missing). The gear (or **Bar settings** in the bar's right-click menu) opens a settings window with sections on the left: Theme and colors (the style, any colour of the bar and the WinRust windows, the bar's opacity), Saved looks (save your own looks and switch between them), Position and size (bottom / top / left / right edge, auto-hide, bar, icon and text size), Buttons on the bar (centered or at the left end like Windows 10, Start in the far left corner, which buttons show), Windows and notifications (snapping, tiling, a bar on every monitor, Alt+Tab), Language and Reset; changes apply at once, the keyboard works too (arrows, Enter, Tab, Esc). App buttons are reordered by dragging Also: Start groups apps by their Start menu folder (pinned apps stay on top, the rest stay listed); with the wide search field on, you type right in it and the results open over it; built-in CPU and memory widgets; each extra monitor's bar can show its own tray icons; a middle click while dragging a window sends it to the next monitor. |
| **rust-explorer** | A file manager with tabs, and the desktop Recycle Bin, WSL and OneDrive in the left pane; Open in Terminal / VS Code; optionally all folders in one window; files copy to and from phones. | Folders and drives open in it; **Explorer stops being the shell** (comes back by itself if topbar fails). On fresh installs, adjusts the startup settings of InventorySvc and DoSvc, and the svchost grouping threshold, when their values can be backed up. Its own copier (several files at once on SSDs, unbuffered for big files, progress in the status line) and right-click **Compress to ZIP** (all cores) / **Extract here** (ZIP and 7z), our own ZIP engine; a `.zip` opens like a folder (browse, copy out, open files from it). "Show in folder" from other programs selects the file (for the common folders: Downloads, Documents, Desktop, Pictures, Music, Videos and pinned ones, also when no window is open); the mouse back / forward buttons work; right click the desktop to hide or scale its icons and text, or for Display settings and Personalize; the desktop and folder menus also open cmd or PowerShell as administrator in that folder; phones and cameras show up under Portable devices (browse, open files). Requires topbar |
| **rust-explorer-app** | Only the rust-explorer file manager, next to the regular Windows taskbar ("WinRust Explorer" in Start); topbar is not needed. In Custom under Extras | Nothing, apart from the file and a shortcut |
| **wiztree** | A disk-usage map ("WinRust Disk" in Start) | Nothing, apart from the file and a shortcut |
| **photoview** | A fast photo viewer | Adds it to "Open with" (it does not become the default) |
| **wintools** | Own Notepad, Calculator, Registry Editor, Event Viewer, Device Manager, Disk Management, media player and notification popups. Disk Management formats, resizes, creates and deletes only non-system volumes; notifications show only its own | Follow the chosen WinRust style. Replaces Notepad, Calculator, regedit, Event Viewer, Device Manager, Disk Management and Windows Media Player through IFEO; uninstall brings them back |
| **rust-settings** | Settings in Rust: display (resolution, refresh rate), sound (volume), power plan and drive space, per-app volume and device choice, night light, display arrangement by dragging, network adapters, Wi-Fi on every adapter (password or 802.1X), VPN and proxy, mobile hotspot (name, password), Bluetooth, apps, Windows Update, disk cleanup, theme, about The **Right-click menu** page turns off what programs add to that menu (reversible, takes effect after the file manager restarts). Bluetooth file transfer, data received and sent per adapter, and programs with size and install date. | Nothing, apart from the file and a shortcut. Win+I and the bar menus open this window instead of Windows Settings (only a few rare pages still open the system ones) |
| **debloat** | Off: telemetry, diagnostics, Copilot, Recall, Start ads, Edge in the background | Services and registry policies; old values are saved and restored on uninstall. **Command line only:** `install debloat --yes` |
| **purge** | Removes the bundled junk like Tiny11 does: Clipchamp, News, Weather, Xbox overlays, Teams, Cortana, Widgets, Skype and more, plus telemetry tasks | **IRREVERSIBLE, no undo.** Apps are removed for all users and from the image; the Store, Settings, Start and runtimes stay. Run `purge.exe` first: it only lists. **Command line only:** `install purge --yes` (OneDrive and Edge: `purge.exe --apply --onedrive --edge`) |

On the WinRust desktop, right-click empty space and enable **Use WinRust theme for icon menus** to match the top level of icon context menus to the active look. This is off by default and takes effect the next time you open a menu. Shell commands and extension submenus keep their native behavior; extensions that draw their own items still draw them.

Every change is reversible: uninstall puts back the values that were there before.

### Styles

The gear at the left end of the bar opens **Bar settings**; a style picked on its **Theme** page applies at once to the bar, the file manager (rust-explorer) and the search window (Alt+Space):

| Style | Look |
|---|---|
| **Normal** | Windows 11 blue, the bar at the bottom |
| **Terminal** | Green on black, Consolas, square corners |
| **Floating dock** | A pill-shaped bar in the middle; maximized windows get the whole screen, the dock slides away over them and comes back at the bottom edge |
| **Tiling** | A thin bar at the top, amber accent, rounded like Normal; "Tile the windows" puts the open windows side by side |
| **White road** | Light ivory with gold: faint low-poly triangles, some traced in gold, behind the bar, its panels and rust-settings |
| **Ruby** | Deep garnet with a bright ruby accent: a smooth top-to-bottom gradient with a soft gloss, behind the bar and its panels |
| **Windows 98** (BETA) | Classic grey with a navy accent, square corners, Tahoma. Colours, corners and font only: no 3D bevels yet |
| **Windows 7** (BETA) | Aero-like glass blue with white text |

The settings window also sets the bar position (bottom, top, left or right: a side bar shows icons only and the panels open next to it), icon size, and auto-hide. Ctrl+Alt+T tiles the open windows.

To change looks with Windows, open **Saved looks → Follow Windows** and choose a saved look for both **Light** and **Dark**. WinRust uses the Windows **app** mode, including when Windows uses different app and system modes. **Use the fixed look** restores your previous manual settings. Picking a theme or applying a look directly also exits automatic switching.

The optional `%ProgramData%\WinRust\windows-looks.txt` contains `light=<saved look name>` and `dark=<saved look name>`, one per line. An incomplete pair or a deleted look leaves the fixed appearance in use. Switching Windows modes does not write the saved looks or the manual appearance files.


The choice is stored in `%ProgramData%\WinRust\style.txt`.

For a teal floating dock, append the two lines from [Mist Teal](assets/themes/mist-teal.txt) to `%ProgramData%\WinRust\themes.txt` (a UTF-8 text file). Open **Bar settings → Saved looks** and pick **Mist Teal Light** or **Mist Teal Dark**.

Turn on **Transparent preview background** in the bar settings (transparency section) to make the edges of Alt+Tab and taskbar window previews translucent. Window cards, titles and live thumbnails stay solid. This option is off by default and independent of **Bar opacity**.

### Benchmark

One-off measurements on one machine (Windows 11 IoT Enterprise 10.0.26300, RTX 4060 Laptop, NTFS). Treat them as orders of magnitude, not lab numbers.

| What | Windows | WinRust | Difference |
|---|---|---|---|
| File search (rust-search over all of C: vs `dir /s` over one folder) | 8,340 ms | 45 ms | **185×** · 99.5% faster |
| Same vs `Get-ChildItem -Recurse` | 16,200 – 28,600 ms | 45 ms | **360–636×** · 99.7–99.8% faster |
| Open a folder window (rust-explorer, median of 5 runs) | 420 ms | 60 ms | **7×** · 86% faster |
| Shell memory (topbar + rust-explorer + rs-shell + reshell vs explorer.exe) | 366 MB | 46 MB | **8×** · 87% less |
| Same, plus the search index (53 MB) | 366 MB | 99 MB | **3.7×** · 73% less |
| File manager binary size (now with ZIP and 7z inside) | 3,280 KB | 1,284 KB | **2.6×** · 61% smaller |
| Task manager binary size | 5,791 KB | 1,186 KB | **4.9×** · 80% smaller |
| Idle CPU of the bar (topbar after optimization, % of one core) | 0.00–0.10% (explorer) | 0.05–0.10% | on par with Explorer |
| Copy 5,000 small files, ~160 MB (rust-explorer: IFileOperation, Explorer's engine, vs its own copier) | 16.3 s | 2.3 s | **7×** · 86% faster |
| Copy one 1 GB file (same) | 0.58 s | 0.60 s | equal |
| Pack the same 5,000 files into ZIP (`Compress-Archive` vs rust-explorer's Compress to ZIP) | 48.4 s | 0.75 s | **64×** · 98% faster |

In short: **61–99% faster or smaller in the size/speed tests, equal on idle CPU and on copying one big file.** Caveats: rs searches a ready-made MFT index (it pays 53 MB of memory for that), while `dir` and PowerShell walk the disk from scratch; explorer.exe was still running with its windows during the test, so the memory gain is slightly overstated; Windows Search and the stock Task Manager were not compared. The copy and ZIP runs (`cargo test -p rust-explorer --release bench -- --ignored`) were single runs on data that was just written, so both sides read from the memory cache; our ZIP was slightly bigger (0.9 MB vs 0.7 MB) because each file is compressed on its own core.

#### Background load

The programs that stay running, before and after the event-driven rework of v0.5.7, on the same machine: CPU time used over 60 s of an idle desktop (the process's `TotalProcessorTime`), private memory and open handles. "Before" is the build that was installed just before the rework.

| Program | Idle CPU before | Idle CPU after | Private memory before | after | Handles before | after |
|---|---|---|---|---|---|---|
| topbar | 6.3 ms/s (0.63% of a core) | 0.5 ms/s (0.05%) | 9.2 MB | 7.7 MB | 459 | 426 |
| rs-launcher (Alt+Space, hidden) | 6.3 ms/s (0.63%) | 0 | 12.7 MB | 1.4 MB | 800 | 110 |
| rs-shell | 2.1 ms/s (0.21%) | 0 | 1.2 MB | 1.3 MB | 95 | 102 |
| rs (search index service) | 0 | 0.26 ms/s | 59.6 MB | 56.7 MB | 70 | 70 |

What changed: the bar follows window events instead of listing every window twice a second, and draws its background once instead of on every frame; rs-launcher no longer refreshes the whole process list every 2 s; rs-shell stopped starting reg.exe and taking process snapshots. The idle-CPU row of the table above was measured another way, before this work.

### WinRust's community

<p align="center">
  <a href="https://discord.gg/5H4r7kBsxP"><img src="https://img.shields.io/badge/Discord-WinRust%20community-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Discord" height="42"></a>
</p>
<p align="center">WinRust's own Discord: questions, help, ideas and setups, with other users and WinRust's developer, in English and Russian.</p>

- **A bug in this copy's taskbar or Start changes?** [Open an issue here](https://github.com/exepert-ai/rust-taskbar-win11/issues/new). For the rest of WinRust, [open an issue upstream](https://github.com/Lemxy/WinRust/issues/new). Say your Windows version and which plugins are installed; if the installer is involved, attach the end of `%ProgramData%\plugin-launcher\install.log`. WinRust's issues take English or Russian.
- **Pull requests to WinRust are welcome.** One fix or one feature per PR, built and tested (`cargo test --workspace`). Big PRs that mix many changes are hard to review and get closed.
- **Translations** live in the code: the `t!` / `tf!` macros in `common/`. A new language means adding it there and to every text.

---

## For developers

### Layout
```
src/            the installer (plugin-launcher.exe)
  main.rs         the plugin table PLUGINS: name, texts, install/uninstall pair, icon
  install/        what each plugin changes and how it is undone (one file per plugin)
  cli.rs, ui.rs   the command line and the window; both call the same install functions
common/         winrust-common: language switch (t!/tf!: 12 languages), UI styles and palettes, reg.exe output parser, NTFS MFT reader
plugins/        sources of every plugin, each its own crate
ReShell/        reshell (desktop hotkeys, topbar safety net), ships with topbar
payload.txt     the exes embedded into the installer, and where the build puts them
payload/        those exes once built (not in git)
scripts/        build, update, release
```
Everything is one cargo workspace (one `Cargo.lock`, every exe in `target\release`). `plugins/rust-search` and `plugins/chrome-rs` build separately because they need `panic = "unwind"` (see `Cargo.toml`).

### Adding a language
`t!("русский", "english", ja: "日本語", pt: "português", zh: "中文", ko: "한국어")` and `tf!(…)` return each text in the current language. Russian and English are required; the others are optional (`ja:`, `pt:`, `zh:`, `cs:`, `es:`, `de:`, `fr:`, `tr:`, `tw:`, `ko:`) and show the English text when missing. The languages are the `Lang` enum in `common/src/lib.rs`.

### Build
Needs Windows x64, Rust stable (1.88+) with the MSVC toolchain.
```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
```
Result: `target\release\plugin-launcher.exe`, with every plugin inside. Close a running installer first. Tests: `cargo test --workspace` (and `cargo test` in `plugins\rust-search`). CI runs the same on every push (`.github/workflows/build.yml`).

| Script | What it does |
|---|---|
| `build-all.ps1` | everything: plugins → `payload\` → installer |
| `build-plugins.ps1` | plugins only → `payload\` (no installer rebuild) |
| `update-plugin.ps1 <plugin>` | rebuild and reinstall one installed plugin without rebuilding the installer (asks for admin via UAC) |
| `user-mode.ps1`, `dev-update.ps1` | developer mode: run topbar, rust-explorer, rs-shell and reshell from `%LOCALAPPDATA%` on top of Explorer, swap them without admin |
| `check.ps1` | clippy and tests of all three projects; notes for coding agents are in [AGENTS.md](AGENTS.md) |
| `bench.ps1` | the search and Task Manager benchmark |
| `publish.ps1`, `release.ps1` | commit and push; GitHub release with `WinRust.exe` |

### Command line
From a terminal **with administrator rights**:
```
plugin-launcher list
plugin-launcher install <plugin>... --yes (one or more names, or `all` for the default components; without --yes it only prints warnings)
plugin-launcher install <plugin>...|all --dry-run --json
plugin-launcher update <plugin>|all        (reinstall from payload\ next to the exe)
plugin-launcher uninstall <plugin>
plugin-launcher rollback --yes           (remove everything)
plugin-launcher try [minutes]            (the bar for 15 min from a temporary folder, then everything as it was)
plugin-launcher autoupdate               (one update check now: what the WinRust-update task runs)
plugin-launcher profile export <file>    (this user's WinRust settings into a settings profile)
plugin-launcher profile import <file> [--with-mods]
plugin-launcher install <plugin>...|all --yes --profile <file> [--with-mods]   (the profile's settings first, then the install)
```

Before installing, run `plugin-launcher install rust-explorer topbar --dry-run --json`. It prints one JSON object to stdout with a `components` array. Each entry has a one-based `order`, a `name` and a `warning`. For example, `topbar` is listed before `rust-explorer` even if you name it second. This is the order in which `install` considers the selected components. An actual install skips components that are already installed. The preview leaves settings and files alone, including the installer language. Use both flags without `--yes` or `--lang`.

To include `rust-explorer` in a fresh bulk install, run `plugin-launcher install all rust-explorer --yes`. If `topbar` is already installed, you can install `rust-explorer` on its own.
Several plugins in one command are installed in the table's order (topbar before rust-explorer); one that fails does not stop the rest. Exit codes: 0 success, 1 error (at least one plugin failed), 2 bad arguments or no `--yes`. With no arguments the window opens. Install log: `%ProgramData%\plugin-launcher\install.log`.

### Native desktop compatibility

For wallpaper engines and desktop organisers that need Windows Explorer's desktop,
the overlay supports an opt-in [native desktop mode](docs/native-desktop.md).
It keeps the WinRust taskbar and tools while Windows owns desktop icons and menus.

### Adding a plugin
1. A crate in `plugins/<name>`, added to `members` in the root `Cargo.toml`.
2. A line in `payload.txt`.
3. `src/install/<name>.rs` with an install/uninstall pair (and a `mod` line in `src/install/mod.rs`). Save the original values before changing anything, so uninstall can put them back.
4. An entry in `PLUGINS` (`src/main.rs`). The window, its height and the command line pick it up on their own.

## Credits and licence

- **[WinRust](https://github.com/Lemxy/WinRust)** by Lemxy and its [contributors](CONTRIBUTORS.md): everything this is built on.
- **Pinned Groups** from [Lemxy/WinRust#669](https://github.com/Lemxy/WinRust/pull/669) by theguy000.
- Some of these changes are also offered to WinRust as pull requests.
- WinRust's README in other languages (it describes WinRust itself): [Русский](README.ru.md) · [日本語](README.ja.md) · [Português (Brasil)](README.pt-BR.md) · [简体中文](README.zh.md) · [한국어](README.ko.md) · [Français](README.fr.md)

Licensed like WinRust, under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

---

<p align="center">
  <img src="assets/rust-taskbar-logo.svg" alt="" width="42"><br>
  <sub>Rust Taskbar for Windows 11 · built on <a href="https://github.com/Lemxy/WinRust">WinRust</a> · <a href="https://github.com/exepert-ai/rust-taskbar-win11/issues/new">Report a bug</a></sub>
</p>
