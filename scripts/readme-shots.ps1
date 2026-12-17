# The README's Start screenshots, drawn off screen from a demo setup of their own: shortcuts to common apps, groups,
# colours and fonts in a folder of their own, so none of this PC's apps, groups or user name show.
# Needs target\release\topbar.exe (cargo build --release -p topbar) and Python with Pillow for the WebP files.
#   readme-shots.ps1                     every shot, raw PNGs in <Root>\raw, then scripts\readme_shots.py -> docs\screenshots
#   readme-shots.ps1 -Only hero,fold     some of them
param([string]$Root = (Join-Path $env:TEMP 'rust-taskbar-readme'), [string[]]$Only = @(), [switch]$NoWebp)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot
$exe = Join-Path $repo 'target\release\topbar.exe'
if (-not (Test-Path $exe)) { throw "build it first: cargo build --release -p topbar" }

# a demo folder of our own: its setup and renders are made again on every run (only if it is ours; <Root>\win, the
# window captures, stays)
$mark = Join-Path $Root '.readme-shots'
if ((Test-Path $Root) -and -not (Test-Path $mark)) { throw "$Root exists and is not a demo folder made by this script" }
$appdata = Join-Path $Root 'AppData'
$progdata = Join-Path $Root 'ProgramData'
$menu = Join-Path $progdata 'Microsoft\Windows\Start Menu\Programs'
$raw = Join-Path $Root 'raw'
foreach ($d in @($appdata, $progdata) + @(if (-not $Only) { $raw })) { if (Test-Path $d) { Remove-Item $d -Recurse -Force } } # -Only keeps the other renders
New-Item -ItemType Directory -Force $appdata, (Join-Path $progdata 'WinRust'), $menu, $raw | Out-Null
Set-Content $mark 'made by scripts\readme-shots.ps1'

# the demo apps: name, group ('' = the Pinned row), where it may be installed, days since it was installed, tile size
$pf = $env:ProgramFiles; $pf86 = ${env:ProgramFiles(x86)}; $la = $env:LOCALAPPDATA; $win = $env:SystemRoot
$apps = @(
    @('File Explorer', '', @("$win\explorer.exe"), 400, ''),
    @('Task Manager', '', @("$win\System32\Taskmgr.exe"), 400, ''),
    @('Control Panel', '', @("$win\System32\control.exe"), 400, ''),
    @('Microsoft Edge', 'Browsers', @("$pf86\Microsoft\Edge\Application\msedge.exe", "$pf\Microsoft\Edge\Application\msedge.exe"), 300, 'w'),
    @('Google Chrome', 'Browsers', @("$pf\Google\Chrome\Application\chrome.exe", "$la\Google\Chrome\Application\chrome.exe"), 250, ''),
    @('Firefox', 'Browsers', @("$pf\Mozilla Firefox\firefox.exe"), 11, ''),
    @('Opera', 'Browsers', @("$la\Programs\Opera\opera.exe"), 120, ''),
    @('Visual Studio Code', 'Code', @("$pf\Microsoft VS Code\Code.exe", "$la\Programs\Microsoft VS Code\Code.exe"), 200, 'l'),
    @('Cursor', 'Code', @("$la\Programs\cursor\Cursor.exe"), 90, ''),
    @('Zed', 'Code', @("$la\Programs\Zed\Zed.exe"), 2, ''),
    @('Git Bash', 'Code', @("$pf\Git\git-bash.exe"), 300, ''),
    @('Docker Desktop', 'Code', @("$pf\Docker\Docker\Docker Desktop.exe"), 7, ''),
    @('Discord', 'Chat', @("$la\Discord\Discord.exe"), 150, ''),
    @('Zoom', 'Chat', @("$pf\Zoom\bin\Zoom.exe", "$env:APPDATA\Zoom\bin\Zoom.exe"), 180, ''),
    @('OBS Studio', 'Media', @("$pf\obs-studio\bin\64bit\obs64.exe"), 4, 'w'),
    @('VLC media player', 'Media', @("$pf\VideoLAN\VLC\vlc.exe"), 365, ''),
    @('HandBrake', 'Media', @("$pf\HandBrake\HandBrake.exe"), 100, ''),
    @('Audacity', 'Media', @("$pf\Audacity\Audacity.exe"), 140, ''),
    @('REAPER', 'Media', @("$pf\REAPER (x64)\reaper.exe"), 160, ''),
    @('Steam', 'Games', @("$pf86\Steam\steam.exe"), 380, ''),
    @('Epic Games Launcher', 'Games', @("$pf86\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"), 330, ''),
    @('Calculator', 'Tools', @("$win\System32\calc.exe"), 400, 's'),
    @('Notepad', 'Tools', @("$win\System32\notepad.exe", "$win\notepad.exe"), 400, 's'),
    @('7-Zip File Manager', 'Tools', @("$pf\7-Zip\7zFM.exe"), 260, ''),
    @('FileZilla', 'Tools', @("$pf\FileZilla FTP Client\filezilla.exe"), 210, ''),
    @('LM Studio', 'Tools', @("$pf\LM Studio\LM Studio.exe"), 1, '')
)
$shell = New-Object -ComObject WScript.Shell
$groups = [ordered]@{ '' = @() }
$sizes = @()
foreach ($a in $apps) {
    $target = $a[2] | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $target) { continue }
    $lnk = Join-Path $menu ($a[0] + '.lnk')
    $s = $shell.CreateShortcut($lnk); $s.TargetPath = $target; $s.Save()
    (Get-Item $lnk).CreationTime = (Get-Date).AddDays(-$a[3]).AddHours(-$a[3] % 7)
    if (-not $groups.Contains($a[1])) { $groups[$a[1]] = @() }
    $groups[$a[1]] += $lnk
    if ($a[4]) { $sizes += "$($lnk.ToLower())`t$($a[4])" }
}
$pins = @($groups[''])
foreach ($g in $groups.Keys) { if ($g) { $pins += "[$g]"; $pins += $groups[$g] | ForEach-Object { "  $_" } } }
function Write-Text([string]$path, [string[]]$lines) { [IO.File]::WriteAllText($path, ($lines -join "`r`n") + "`r`n") } # UTF-8, no BOM
Write-Text (Join-Path $appdata 'topbar-start.txt') $pins
Write-Text (Join-Path $appdata 'topbar-start-sizes.txt') $sizes
Write-Text (Join-Path $appdata 'topbar-start-collapsed.txt') @('games')
Write-Text (Join-Path $progdata 'WinRust\lang.txt') @('en')

# the look every shot starts from; a shot changes what it shows
$base = [ordered]@{
    'start-group-style' = 1; 'start-group-cards' = 1; 'start-head-above' = 1; 'start-all-page' = 2; 'start-columns' = 1
    'start-width' = 1240; 'start-height' = 1040; 'start-icon-size' = 2; 'start-card-palette' = 11; 'start-card-tint' = 0
    'start-no-anim' = 0; 'start-store' = 0; 'start-rgb' = 0
}
foreach ($k in $base.Keys) { [IO.File]::WriteAllText((Join-Path $appdata "topbar-$k.txt"), "$($base[$k])") } # Bar settings shows the same
$segoe = 'headings=Segoe UI Variable Display;16;600|apps=Segoe UI Variable Text;13;400|text=Segoe UI Variable Text;13;400'
$shots = @(
    @{ n = 'hero'; style = 'win11-dark' },
    @{ n = 'style-ruby'; style = 'ruby' },
    @{ n = 'style-terminal'; style = 'terminal'; fonts = '' },
    @{ n = 'style-road'; style = 'road' },
    @{ n = 'colors-synthwave'; style = 'win11-dark'; o = @{ 'start-card-palette' = 6; 'start-card-tint' = 2; 'start-card-parts' = 4 } },
    @{ n = 'colors-one'; style = 'win11-dark'; o = @{ 'start-card-palette' = 0; 'start-card-color' = 0x18F9D2A; 'start-card-tint' = 2 } },
    @{ n = 'heads-inside'; style = 'win11-dark'; o = @{ 'start-head-above' = 0; 'start-all-page' = 1 } },
    @{ n = 'heads-above'; style = 'win11-dark'; o = @{ 'start-all-page' = 1 } },
    @{ n = 'icons-small'; style = 'win11-dark'; o = @{ 'start-icon-size' = 1; 'start-all-page' = 1 } },
    @{ n = 'icons-huge'; style = 'win11-dark'; o = @{ 'start-icon-size' = 4; 'start-all-page' = 1 } },
    @{ n = 'fonts-serif'; style = 'win11-dark'; fonts = 'headings=Georgia;20;700|apps=Georgia;14;400|text=Georgia;14;400'; o = @{ 'start-all-page' = 1 } },
    @{ n = 'fonts-mono'; style = 'win11-dark'; fonts = 'headings=Cascadia Code;17;700|apps=Cascadia Code;13;400|text=Cascadia Code;13;400'; o = @{ 'start-all-page' = 1 } },
    @{ n = 'lights'; style = 'win11-dark'; o = @{ 'start-rgb' = 1; 'start-rgb-speed' = 2; 'start-card-palette' = 1; 'start-all-page' = 1 }; clip = 'lights;61' },
    @{ n = 'fold'; style = 'win11-dark'; o = @{ 'start-all-page' = 1 }; clip = 'fold;48' },
    @{ n = 'menu'; style = 'win11-dark'; clip = 'menu;2' }
)
# the bench runs with these in its environment; this session gets its own back afterwards
$keep = @{}; foreach ($k in 'APPDATA', 'ProgramData', 'USERNAME') { $keep[$k] = [Environment]::GetEnvironmentVariable($k) }
try {
foreach ($s in $shots) {
    if ($Only -and $Only -notcontains $s.n) { continue }
    Set-Content (Join-Path $progdata 'WinRust\style.txt') $s.style -NoNewline -Encoding ascii
    $o = [ordered]@{}; foreach ($k in $base.Keys) { $o[$k] = $base[$k] }
    if ($s.o) { foreach ($k in $s.o.Keys) { $o[$k] = $s.o[$k] } }
    $env:APPDATA = $appdata; $env:ProgramData = $progdata; $env:USERNAME = 'Alex'; $env:TOPBAR_BENCH_DEMO = '1'
    $env:TOPBAR_BENCH_OPTS = ($o.Keys | ForEach-Object { "$_=$($o[$_])" }) -join ','
    $env:TOPBAR_BENCH_FONTS = if ($s.ContainsKey('fonts')) { $s.fonts } else { $segoe }
    $env:TOPBAR_BENCH_CLIP = if ($s.clip) { "$($s.clip);$(Join-Path $raw $s.n)" } else { '' }
    $p = Start-Process $exe -ArgumentList '--bench', 'start', '0', (Join-Path $raw "$($s.n).txt") -PassThru -WindowStyle Hidden
    if (-not $p.WaitForExit(180000)) { Stop-Process -Id $p.Id -Force; throw "$($s.n): the bench did not finish" }
    "$($s.n): " + (Get-Item (Join-Path $raw "$($s.n).txt.png")).Length + ' bytes'
}
} finally {
    foreach ($k in $keep.Keys) { [Environment]::SetEnvironmentVariable($k, $keep[$k]) }
    foreach ($k in 'TOPBAR_BENCH_DEMO', 'TOPBAR_BENCH_OPTS', 'TOPBAR_BENCH_FONTS', 'TOPBAR_BENCH_CLIP') { [Environment]::SetEnvironmentVariable($k, $null) }
}
if (-not $NoWebp) { python (Join-Path $PSScriptRoot 'readme_shots.py') $raw (Join-Path $repo 'docs\screenshots') }
