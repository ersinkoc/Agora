# Installs the newest published release with install.ps1 into scratch folders, under PowerShell 7 and Windows PowerShell 5.1 (what
# `irm | iex` runs on a stock Windows), and checks that it runs (t-4509). ci.yml's release-install job runs it on Windows;
# scripts/check-release-install.sh does the same with install.sh on Linux and macOS and verifies the desktop installers.
#
#   pwsh -NoProfile -File scripts/check-release-install.ps1            # needs the network: it downloads the release
#   pwsh -NoProfile -File scripts/check-release-install.ps1 -Offline   # skips (the same: AGORA_OFFLINE=1)
#   pwsh -NoProfile -File scripts/check-release-install.ps1 -Desktop   # also install.ps1 -Desktop: writes %LOCALAPPDATA%\Agora
#
# install.ps1 runs from this checkout with a scratch HOME and AGORA_HOME, -Dir, -NoModifyPath and -NoService, never -Unsigned: it must
# verify the checksum and the release signature itself. Then `<dir>\agora.exe --version` must say the newest release's version, found
# here from where `releases/latest` redirects, apart from the installer; the scratch home must hold only the pinned release key, equal
# to docs/security/release-key.pub; and the user PATH in the registry must be as it was. A download that fails is a failure, never a
# skip: only -Offline skips. install.ps1 installs the desktop app by default (t-8934), so this runs it with -NoDesktop; with -Desktop it
# is run with -Desktop instead (ADR-0048 Amendment G), which installs the app for this user into %LOCALAPPDATA%\Agora, and its program
# must say the release's version; only ci.yml passes it, on a throwaway runner (by hand it would replace the real app). Prints one line
# per check and exits non-zero on a failure.

param([switch]$Offline, [switch]$Desktop)

$ErrorActionPreference = 'Stop'
if ($Offline -or ($env:AGORA_OFFLINE -and $env:AGORA_OFFLINE -ne '0')) {
    Write-Host 'check-release-install: skipped (offline)'
    exit 0
}
function Fail([string]$why) { Write-Host "FAIL  $why"; exit 1 }
function Ok([string]$what) { Write-Host "ok    $what" }

$root = Split-Path -Parent $PSScriptRoot
$installer = Join-Path $root 'install.ps1'
$releaseKey = (Get-Content -Raw -LiteralPath (Join-Path $root 'docs/security/release-key.pub')).Trim()

# The program's name and where it is published, as install.ps1 says them (the one place they are written).
$source = Get-Content -Raw -LiteralPath $installer
if ($source -notmatch "\`$Bin = '([^']+)'") { Fail 'install.ps1 names no $Bin' }
$bin = $Matches[1]
if ($source -notmatch "\`$Repos = @\(([^)]+)\)") { Fail 'install.ps1 names no $Repos' }
$repos = @([regex]::Matches($Matches[1], "'([^']+)'") | ForEach-Object { $_.Groups[1].Value })

# The newest release, apart from the installer: where `releases/latest` redirects (Windows' own curl.exe), on the first repository
# that has one (the installer tries them in the same order).
$tag = ''
foreach ($repo in $repos) {
    $base = "https://github.com/$repo/releases"
    $where = & curl.exe --fail --silent --show-error --location --proto '=https' --tlsv1.2 --retry 3 --max-time 60 -o NUL -w '%{url_effective}' "$base/latest"
    if ($LASTEXITCODE -ne 0) { continue }
    $tag = ([string]$where).TrimEnd('/').Split('/')[-1]
    if ($tag -notmatch '^v[0-9][0-9.]*$') { Fail "$base/latest leads to $where, not a release tag" }
    break
}
if (-not $tag) { Fail "could not reach releases/latest of any of: $($repos -join ', ')" }
$version = $tag.Substring(1)
Ok "the newest release is $version"

function Get-UserPath {
    $k = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment')
    try { [string]$k.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) } finally { $k.Close() }
}

$shells = @('pwsh', 'powershell') | Where-Object { Get-Command "$_.exe" -CommandType Application -ErrorAction SilentlyContinue }
if (-not ($shells -contains 'pwsh')) { Fail 'pwsh.exe is not on PATH' }
if (-not ($shells -contains 'powershell')) { Write-Host 'skip  Windows PowerShell 5.1 (powershell.exe) is not on this machine' }

foreach ($shell in $shells) {
    $scratch = Join-Path ([IO.Path]::GetTempPath()) ("$bin-check-" + [Guid]::NewGuid().ToString('N'))
    $home_ = Join-Path $scratch 'home'
    $dir = Join-Path $scratch 'bin'
    New-Item -ItemType Directory -Force -Path $home_ | Out-Null
    $pathBefore = Get-UserPath
    $saved = @{}
    foreach ($n in @('HOME', 'AGORA_HOME', 'AGORA_VERSION', 'AGORA_INSTALL_DIR')) { $saved[$n] = [Environment]::GetEnvironmentVariable($n) }
    try {
        # Nothing of the runner's home: only what the installer writes is in the scratch home.
        $env:HOME = $home_
        $env:AGORA_HOME = Join-Path $home_ ".$bin"
        $env:AGORA_VERSION = $null
        $env:AGORA_INSTALL_DIR = $null
        # The child's error output is its text here, not an error of this script.
        $ErrorActionPreference = 'Continue'
        $installArgs = @('-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', $installer, '-Dir', $dir, '-NoModifyPath', '-NoService')
        $installArgs += $(if ($Desktop) { '-Desktop' } else { '-NoDesktop' })
        $out = & "$shell.exe" @installArgs 2>&1
        $code = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
        $lines = @($out | ForEach-Object { "$_" })
        $lines | ForEach-Object { Write-Host $_ }
        if ($code -ne 0) { Fail "install.ps1 under $shell failed (exit $code)" }
        if (-not ($lines -contains 'Checksum and release signature verified')) {
            Fail "install.ps1 under $shell did not say it verified the release signature"
        }

        $exe = Join-Path $dir "$bin.exe"
        $said = [string](& $exe --version 2>&1 | Select-Object -First 1)
        if ($said -ne "Agora $version") { Fail "the program install.ps1 put in place under $shell says '$said', not 'Agora $version'" }
        Ok "install.ps1 under $shell installed $version into a scratch folder and '$bin --version' says '$said'"
        # ADR-0188 (S3): the second name wing.exe is the program too. A release before 0.3.99 does not know it, and gets none.
        $wingExe = Join-Path $dir 'wing.exe'
        if ([version]$version -ge [version]'0.3.99') {
            if (-not (Test-Path -LiteralPath $wingExe)) { Fail "install.ps1 under $shell made no second name wing.exe" }
            $wingSaid = [string](& $wingExe --version 2>&1 | Select-Object -First 1)
            if ($wingSaid -ne "Agora $version") { Fail "the second name wing.exe says '$wingSaid', not 'Agora $version'" }
            Ok "install.ps1 under $shell made the second name wing.exe, and it says '$wingSaid'"
        }
        else {
            if (Test-Path -LiteralPath $wingExe) { Fail "install.ps1 under $shell made the second name wing.exe beside $version, which does not know it" }
            Ok "install.ps1 under $shell made no second name wing.exe beside $version, which does not know it"
        }
        if ($Desktop) {
            # From 0.3.63 the release's signed desktop manifest is checked too (ADR-0019 Amendment B), and the line says so.
            $appLine = 'Desktop app: checksum and release signature verified'
            if ([version](($version -split '-')[0]) -ge [version]'0.3.63') {
                $appLine = 'Desktop app: checksum, release signature and desktop manifest verified'
            }
            if (-not ($lines -contains $appLine)) { Fail "install.ps1 -Desktop under $shell did not say '$appLine'" }
            # A running app is left as it is, so the copy in place is not this run's: nothing of it was checked (by hand on a desktop).
            if (@($lines | Where-Object { $_ -like '*the desktop app is running*' }).Count -gt 0) {
                Fail "the desktop app is running, so install.ps1 under $shell left it as it is and nothing of it was checked: quit it, then run the check again"
            }
            $appExe = @('Agora.exe', "$bin-desktop.exe") | ForEach-Object { Join-Path $env:LOCALAPPDATA "Agora\$_" } |
                Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
            if (-not $appExe) { Fail "install.ps1 -Desktop under $shell installed no desktop app in $env:LOCALAPPDATA\Agora" }
            $appSaid = ([string](Get-Item -LiteralPath $appExe).VersionInfo.ProductVersion).Trim()
            if ($appSaid -ne $version) { Fail "the desktop app install.ps1 -Desktop installed under $shell says $appSaid, not $version" }
            Ok "install.ps1 -Desktop under $shell installed the desktop app $appExe $appSaid"
        }

        $keyFile = Join-Path $env:AGORA_HOME 'release-key'
        if (-not (Test-Path -LiteralPath $keyFile) -or (Get-Content -Raw -LiteralPath $keyFile).Trim() -ne $releaseKey) {
            Fail "the release key install.ps1 pinned under $shell is not docs/security/release-key.pub"
        }
        $left = @(Get-ChildItem -LiteralPath $home_ -Recurse -File -Force | ForEach-Object { $_.FullName.Substring($home_.Length + 1) })
        if ($left.Count -ne 1 -or $left[0] -ne ".$bin\release-key") { Fail "install.ps1 under $shell left other files in the scratch home: $($left -join ', ')" }
        if ((Get-UserPath) -ne $pathBefore) { Fail "install.ps1 under $shell changed the user PATH despite -NoModifyPath" }
        Ok "under $shell the scratch home holds only the pinned release key and the user PATH is unchanged"
    }
    finally {
        foreach ($n in $saved.Keys) { [Environment]::SetEnvironmentVariable($n, $saved[$n]) }
        Remove-Item -LiteralPath $scratch -Recurse -Force -ErrorAction SilentlyContinue
    }
}
