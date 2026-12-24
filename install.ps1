# Installs the newest Agora release for this user on Windows, checked before anything changes:
#
#   irm https://raw.githubusercontent.com/ersinkoc/Agora/main/install.ps1 | iex
#   & ([scriptblock]::Create((irm https://raw.githubusercontent.com/ersinkoc/Agora/main/install.ps1))) -Version 0.3.44 -Service
#
# - Downloads the program for Windows from the release, with its `.sha256` and `.sig`, and checks both: the checksum, and the
#   signature against the release key below (`ssh-keygen -Y verify` from Windows' OpenSSH client, the same check `agora update` makes);
#   then that it is the version asked for: from 0.3.50 by the release's signed manifest (its version, and this program's size and
#   SHA-256), before by what the program says. The newest release older than the copy it replaces is installed only when its version
#   is named.
# - Puts it in %LOCALAPPDATA%\Programs\agora (or over the agora.exe already on PATH, when that one is in your profile), without
#   administrator rights, adds the folder to your user PATH when it is missing, and pins the release key in <AGORA_HOME>\release-key
#   so `agora update` can check later releases.
# - On a machine already set up, offers to start Agora at login (`agora service install`); on a new one, `agora` asks that itself.
#   Nothing running is stopped or restarted: a running agora.exe is renamed aside, and keeps running until it restarts.
# - Also the release's desktop app, where the release has one (Windows x64, t-8934), checked the same way (its `.sha256` and `.sig`,
#   and that its setup says it is the version) before anything changes (ADR-0048 Amendment G): its setup runs silently for this user
#   (%LOCALAPPDATA%\Agora), without administrator rights. A running app is left alone. Left out, with one line, for a release older
#   than 0.3.61. -NoDesktop always leaves it out; -Desktop asks for it and refuses, instead of leaving it out, where it cannot be
#   installed.
#
# Written for Windows PowerShell 5.1 and PowerShell 7. Parameters: -Version, -Dir, -NoModifyPath, -Service, -NoService, -Desktop,
# -NoDesktop, -Unsigned, -BaseUrl (the one https release address to use; default: the program's repositories, in order). The same through
# the environment: AGORA_VERSION, AGORA_INSTALL_DIR, AGORA_DESKTOP=1 (or 0), AGORA_BASE_URL.

param(
    [string]$Version = $env:AGORA_VERSION,
    [string]$Dir = $env:AGORA_INSTALL_DIR,
    [switch]$NoModifyPath,
    [switch]$Service,
    [switch]$NoService,
    [switch]$Desktop,
    [switch]$NoDesktop,
    [switch]$Unsigned,
    [string]$BaseUrl = $env:AGORA_BASE_URL
)

# The whole install is one function called on the last line, so a download cut short runs nothing.
function Install-AgoraRelease {
    param([string]$Version, [string]$Dir, [bool]$NoModifyPath, [bool]$Service, [bool]$NoService, [string]$DesktopMode, [bool]$Unsigned, [string]$BaseUrl)

    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'   # Invoke-WebRequest's progress bar makes 5.1 downloads many times slower.
    # The product's name and where it is published: the one place they appear in this script.
    $Bin = 'agora'
    # The repositories the releases are published from, in the order to try them: the one it is published from today, then the program's
    # own after the move (the list is flipped then). Both carry the same release files (GitHub forwards the old address to the new).
    $Repos = @('ersinkoc/Agora', 'agorawing/agora')
    # The address a person is told to run again (the repository that carries the file today: the older one until the move).
    $Repo = $Repos[0]
    # ADR-0188 (S3): the program's second name, a hard link to it (a copy where the folder has none) in the same folder.
    $Second = 'wing'
    # The first release that knows its second name: beside an older one the name would only answer with a usage error.
    $SecondSince = '0.3.99'
    # The desktop app's name: the folder its setup installs into under %LOCALAPPDATA%.
    $AppProduct = 'Agora'
    # docs/security/release-key.pub (scripts/check-docs.sh keeps the two the same).
    $ReleaseKey = 'agora-release ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAuO/WmQDYmsECh5NeOs8iIwdY56M9/CcV94HGYmfiAK'

    # -BaseUrl (AGORA_BASE_URL): the one release address to use, https only, `.../releases` or `.../releases/download`.
    if ($BaseUrl) {
        $b = $BaseUrl.TrimEnd('/')
        if ($b.EndsWith('/download')) { $b = $b.Substring(0, $b.Length - '/download'.Length) }
        if ($b -notmatch '^https://[A-Za-z0-9._~:/@%+=-]+$') { throw "error: -BaseUrl is an https:// address of the releases (.../releases): $BaseUrl" }
        $bases = @($b)
    }
    else { $bases = @($Repos | ForEach-Object { "https://github.com/$_/releases" }) }
    $base = $bases[0]
    $target = 'x86_64-pc-windows-msvc'
    function Fail([string]$why) { throw "error: $why" }
    # Every download comes through here. Windows PowerShell 5.1 follows a redirect from https to plain http without a word (7 refuses
    # one), so there the redirects are followed here, one at a time: at most 5, each to an https address. PowerShell 7 follows them
    # itself under the same two rules, and its refusals are said in the same words. The address said leaves out its user, query and
    # fragment (a release host's redirect carries a signed token in its query). A refused or failed download leaves no file behind;
    # any other failure is the cmdlet's own (a 404 stays a 404).
    function Get-Download([string]$Uri, [string]$OutFile, [switch]$Head) {
        $shown = { param([Uri]$u) $u.GetComponents([UriComponents]::SchemeAndServer -bor [UriComponents]::Path, [UriFormat]::UriEscaped) }
        $at = [Uri]$Uri
        # The first address too (-BaseUrl is refused earlier unless it is https; this holds for every caller).
        if ($at.Scheme -ne 'https') { throw "the download was sent to an address that is not https ($(& $shown $at))" }
        $common = @{ UseBasicParsing = $true; PassThru = $true; Method = $(if ($Head) { 'Head' } else { 'Get' }) }
        if ($OutFile) { $common.OutFile = $OutFile }
        try {
            if ($PSVersionTable.PSVersion.Major -ge 6) {
                try { $r = Invoke-WebRequest @common -Uri $at -MaximumRedirection 5 }
                catch {
                    if ($_.FullyQualifiedErrorId -like 'InsecureRedirection*') { throw "the download was sent to an address that is not https (from $(& $shown $at))" }
                    $st = if ($_.Exception.Response) { [int]$_.Exception.Response.StatusCode } else { 0 }
                    if ($_.FullyQualifiedErrorId -like 'MaximumRedirectExceeded*' -or ($st -ge 300 -and $st -lt 400)) {
                        throw "the download was redirected more than 5 times ($(& $shown $at))"
                    }
                    throw
                }
                # An older PowerShell 7 hands back the redirect it would not follow.
                if ($r -and [int]$r.StatusCode -ge 300 -and [int]$r.StatusCode -lt 400) { throw "the download was sent to an address that is not https (from $(& $shown $at))" }
                return
            }
            for ($hop = 0; ; $hop++) {
                $ev = $null
                $r = Invoke-WebRequest @common -Uri $at -MaximumRedirection 0 -ErrorAction SilentlyContinue -ErrorVariable ev
                $code = if ($r) { [int]$r.StatusCode } else { 0 }
                if ($code -lt 300 -or $code -ge 400) {
                    if (-not $r -and $ev) { throw $ev[0] }
                    return
                }
                if ($OutFile) { Remove-Item -LiteralPath $OutFile -Force -ErrorAction SilentlyContinue }
                $next = [Uri]::new($at, [string]@($r.Headers['Location'])[0])
                if ($hop -ge 5) { throw "the download was redirected more than 5 times ($(& $shown $next))" }
                if ($next.Scheme -ne 'https') { throw "the download was sent to an address that is not https ($(& $shown $next))" }
                $at = $next
            }
        }
        catch {
            if ($OutFile) { Remove-Item -LiteralPath $OutFile -Force -ErrorAction SilentlyContinue }
            throw
        }
    }
    # Give a next step only for the failure we saw. A missing checksum or a refused redirect
    # does not mean that the requested version is missing.
    function Fail-Download($failure, [string]$url, [bool]$program) {
        $e = $failure.Exception
        $detail = ($e.Message -replace '[\r\n]+', ' ').Trim()
        if ($detail.Length -gt 220) { $detail = $detail.Substring(0, 217) + '...' }
        if ($program -and $named -and $e.Response -and [int]$e.Response.StatusCode -eq 404) {
            Fail "There is no Agora $Version for Windows. Check -Version, or leave it out for the newest.`n$detail"
        }
        while ($e) {
            if ($e -is [Net.Sockets.SocketException] -or $e -is [TimeoutException] -or
                ($e -is [Net.WebException] -and $e.Status -in 'NameResolutionFailure', 'ProxyNameResolutionFailure', 'ConnectFailure', 'Timeout', 'ConnectionClosed', 'ReceiveFailure')) {
                $check = if ($BaseUrl) { ' and -BaseUrl' } else { '' }
                Fail "Could not reach $(([Uri]$url).Host). Check this computer's internet connection$check, then try again. Nothing was installed.`n$detail"
            }
            $e = $e.InnerException
        }
        Fail "download failed: $url ($detail)"
    }

    function Fail-InstallFolder {
        Fail "$Dir cannot be used as the install folder (nothing was installed). Please pass -Dir with a folder you can write to."
    }
    # A relative -Dir (or AGORA_INSTALL_DIR) is the folder under the location this runs in (PowerShell's, which .NET's current directory
    # may not be): as given it would go on PATH relative, naming another folder from every other directory (F2462, as install.sh's F2461).
    if ($Dir) {
        try { $Dir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Dir) }
        catch { Fail-InstallFolder }
        if ([IO.File]::Exists($Dir)) { Fail-InstallFolder }
    }
    # Whether version $a is older than $b, comparing each dotted field as a number (0.3.9 is older than 0.3.10); a missing field counts
    # as 0, and a suffix after the numbers (-preview.2) is ignored.
    function Test-Older([string]$a, [string]$b) {
        $x = @(($a -split '-')[0] -split '\.'); $y = @(($b -split '-')[0] -split '\.')
        $n = [Math]::Max($x.Count, $y.Count)
        for ($i = 0; $i -lt $n; $i++) {
            [long]$p = 0; [long]$q = 0
            if ($i -lt $x.Count) { [void][long]::TryParse($x[$i], [ref]$p) }
            if ($i -lt $y.Count) { [void][long]::TryParse($y[$i], [ref]$q) }
            if ($p -lt $q) { return $true }
            if ($p -gt $q) { return $false }
        }
        return $false
    }
    # A version named on purpose (-Version, AGORA_VERSION) may be older than the copy it replaces; the newest by itself may not.
    $named = [bool]$Version

    if (-not [Environment]::Is64BitOperatingSystem) { Fail "no release for 32-bit Windows" }
    # Windows on Arm runs the x64 build under emulation.
    try { [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12 } catch {}

    if ($Version) { $Version = $Version.TrimStart('v') }
    if ($Version -and $Version -notmatch '^[0-9][0-9.]*$') { Fail "not a release version: $Version" }

    # The newest release of the address `$b`, from where `releases/latest` redirects (no API call, no rate limit); the API if that fails.
    $latest = @{}
    function Get-LatestVersion([string]$b) {
        $tag = ''
        try {
            $req = [Net.HttpWebRequest]::Create("$b/latest")
            $req.AllowAutoRedirect = $false
            $req.Method = 'HEAD'
            $req.UserAgent = "$Bin-install"
            try { $resp = $req.GetResponse() }
            catch {
                # PowerShell 7 (.NET) may report the redirect itself as an exception that carries the response.
                $e = $_.Exception
                while ($e -and -not ($e -is [Net.WebException])) { $e = $e.InnerException }
                if (-not $e -or -not $e.Response) { throw }
                $resp = $e.Response
            }
            $where = [string]$resp.Headers['Location']
            $resp.Close()
            $tag = $where.TrimEnd('/').Split('/')[-1]
        }
        catch { $latest[$b] = $_ }
        if (-not $tag.StartsWith('v') -and $b -match '^https://github\.com/([^/]+/[^/]+)/releases$') {
            try { $tag = [string](Invoke-RestMethod -UseBasicParsing -MaximumRedirection 0 -Uri "https://api.github.com/repos/$($Matches[1])/releases/latest").tag_name }
            catch { $tag = '' }
        }
        if ($tag.StartsWith('v') -and $tag.Substring(1) -match '^[0-9][0-9.]*$') { return $tag.Substring(1) }
        return ''
    }

    # Which address the files come from, as `$base`, and `$Version` when none was named (the newest of that address). With several
    # addresses (the default) the one with the highest release whose signed manifest checks out under the release key (a tie: the earlier
    # address): an address
    # that names a release but serves what does not check out, or nothing, is passed by (a stranger's repository at the new address cannot
    # stop an install). $chosen says one was verified; otherwise the first address that answers is used, and every file is checked below
    # as always, whatever the address.
    $chosen = $false; $chosenBase = $null; $chosenV = $null
    $firstOk = $null; $firstV = $null
    $probeDir = Join-Path ([IO.Path]::GetTempPath()) ("$Bin-probe-" + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $probeDir | Out-Null
    try {
        # Whether this OpenSSH can check signatures (before 8.1 it says "unknown option -- Y"): nothing to probe with otherwise.
        $probeKeygen = Get-Command ssh-keygen.exe -ErrorAction SilentlyContinue
        if ($probeKeygen) {
            $empty = Join-Path $probeDir 'empty.txt'
            [IO.File]::WriteAllText($empty, '')
            $null = Start-Process -FilePath $probeKeygen.Source -NoNewWindow -Wait -PassThru -ArgumentList @('-Y', 'verify') `
                -RedirectStandardInput $empty -RedirectStandardOutput (Join-Path $probeDir 'o.txt') -RedirectStandardError (Join-Path $probeDir 'e.txt')
            if ((Get-Content -Raw -LiteralPath (Join-Path $probeDir 'e.txt') -ErrorAction SilentlyContinue) -match 'option -- Y') { $probeKeygen = $null }
        }
        $probeSigners = Join-Path $probeDir 'allowed_signers'
        [IO.File]::WriteAllText($probeSigners, "$ReleaseKey`n", (New-Object Text.UTF8Encoding($false)))
        foreach ($b in $bases) {
            $v = $Version
            if (-not $v) { $v = Get-LatestVersion $b; if (-not $v) { continue } }
            if (-not $firstOk) { $firstOk = $b; $firstV = $v }
            if (-not $probeKeygen) { break }
            if (-not (Test-Older $v '0.3.50')) {
                $m = Join-Path $probeDir 'manifest.json'
                try {
                    Get-Download -Uri "$b/download/v$v/agora-manifest.json" -OutFile $m
                    Get-Download -Uri "$b/download/v$v/agora-manifest.json.sig" -OutFile "$m.sig"
                    $pv = Start-Process -FilePath $probeKeygen.Source -NoNewWindow -Wait -PassThru `
                        -ArgumentList @('-Y', 'verify', '-f', "`"$probeSigners`"", '-I', 'agora-release', '-n', 'agora-release-manifest', '-s', "`"$m.sig`"") `
                        -RedirectStandardInput $m -RedirectStandardOutput (Join-Path $probeDir 'pv-out.txt') -RedirectStandardError (Join-Path $probeDir 'pv-err.txt')
                    if ($pv.ExitCode -eq 0 -and (-not $chosen -or (Test-Older $chosenV $v))) { $chosenBase = $b; $chosenV = $v; $chosen = $true }
                }
                catch {}
            }
        }
    }
    finally { Remove-Item -LiteralPath $probeDir -Recurse -Force -ErrorAction SilentlyContinue }
    if ($chosen) { $base = $chosenBase; $Version = $chosenV }
    else {
        if (-not $firstOk) {
            if ($latest[$bases[0]]) { Fail-Download $latest[$bases[0]] "$($bases[0])/latest" $false }
            Fail "could not find the newest release at $($bases[0])/latest"
        }
        $base = $firstOk
        if (-not $Version) { $Version = $firstV }
    }


    $name = "$Bin-$target.exe"
    # A version named on purpose: the first address that has its checksum file (small) is the one every file comes from; when none has
    # it, the first one is used and the download below says what is missing.
    if ($named -and -not $chosen) {
        foreach ($b in $bases) {
            try { Get-Download -Head -Uri "$b/download/v$Version/$name.sha256"; $base = $b; break }
            catch {}
        }
    }
    $url = "$base/download/v$Version/$name"
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("$Bin-install-" + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $tmp | Out-Null
    try {
        Write-Host "Downloading $Bin $Version for $target"
        $file = Join-Path $tmp $name
        foreach ($pair in @(@($url, $file), @("$url.sha256", "$file.sha256"))) {
            try { Get-Download -Uri $pair[0] -OutFile $pair[1] }
            catch { Fail-Download $_ $pair[0] ($pair[0] -eq $url) }
        }

        $signersProbe = Join-Path $tmp 'empty.txt'
        [IO.File]::WriteAllText($signersProbe, '')
        $want = ((Get-Content -Raw -LiteralPath "$file.sha256").Trim() -split '\s+')[0].ToLowerInvariant()
        $got = (Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash.ToLowerInvariant()
        if ($want.Length -ne 64 -or $want -ne $got) {
            Fail "the checksum does not match: the download is damaged or not the release (nothing was installed)"
        }

        $signed = $false
        $keygen = Get-Command ssh-keygen.exe -ErrorAction SilentlyContinue
        if ($keygen) {
            # OpenSSH before 8.1 (Windows 10 1809 to 20H2 ship 7.7) cannot check signatures: it says "unknown option -- Y".
            $probe = Join-Path $tmp 'probe.txt'
            $null = Start-Process -FilePath $keygen.Source -NoNewWindow -Wait -PassThru -ArgumentList @('-Y', 'verify') `
                -RedirectStandardInput $signersProbe -RedirectStandardOutput (Join-Path $tmp 'probe-out.txt') -RedirectStandardError $probe
            if ((Get-Content -Raw -LiteralPath $probe -ErrorAction SilentlyContinue) -match 'option -- Y') { $keygen = $null }
        }
        if ($keygen) {
            try { Get-Download -Uri "$url.sig" -OutFile "$file.sig" }
            catch { Fail-Download $_ "$url.sig" $false }
            $signers = Join-Path $tmp 'allowed_signers'
            [IO.File]::WriteAllText($signers, "$ReleaseKey`n", (New-Object Text.UTF8Encoding($false)))
            # The program goes to ssh-keygen's standard input as a file: PowerShell's pipeline would turn its bytes into text.
            $p = Start-Process -FilePath $keygen.Source -NoNewWindow -Wait -PassThru `
                -ArgumentList @('-Y', 'verify', '-f', "`"$signers`"", '-I', 'agora-release', '-n', 'file', '-s', "`"$file.sig`"") `
                -RedirectStandardInput $file -RedirectStandardOutput (Join-Path $tmp 'out.txt') -RedirectStandardError (Join-Path $tmp 'err.txt')
            if ($p.ExitCode -ne 0) {
                Fail "the release signature does not verify against the release key (nothing was installed)"
            }
            $signed = $true
            Write-Host "Checksum and release signature verified"
        }
        elseif ($Unsigned) {
            Write-Warning "no ssh-keygen that checks signatures (OpenSSH 8.1 or newer): only the checksum was checked (-Unsigned)"
        }
        else {
            Fail ("ssh-keygen from OpenSSH 8.1 or newer is needed to check the release signature (it is missing or too old). Add " +
                "Settings > System > Optional features > OpenSSH Client and keep Windows updated, or install a newer " +
                "Win32-OpenSSH release (github.com/PowerShell/Win32-OpenSSH); or pass -Unsigned to rely on the checksum alone")
        }

        # A file's signature binds its bytes, not its version: a release host could serve an older signed program under the tag asked
        # for (t-832 F2260). From 0.3.50 a release's signed manifest names its version and each program's size and SHA-256; it is
        # verified first, and only those verified bytes are read. An older release, or one checked by its checksum alone, must say it
        # is the version.
        if ($signed -and -not (Test-Older $Version '0.3.50')) {
            $manifestUrl = "$base/download/v$Version/agora-manifest.json"
            $manifest = Join-Path $tmp 'agora-manifest.json'
            foreach ($pair in @(@($manifestUrl, $manifest), @("$manifestUrl.sig", "$manifest.sig"))) {
                try { Get-Download -Uri $pair[0] -OutFile $pair[1] }
                catch { Fail-Download $_ $pair[0] $false }
            }
            $p = Start-Process -FilePath $keygen.Source -NoNewWindow -Wait -PassThru `
                -ArgumentList @('-Y', 'verify', '-f', "`"$signers`"", '-I', 'agora-release', '-n', 'agora-release-manifest', '-s', "`"$manifest.sig`"") `
                -RedirectStandardInput $manifest -RedirectStandardOutput (Join-Path $tmp 'mout.txt') -RedirectStandardError (Join-Path $tmp 'merr.txt')
            if ($p.ExitCode -ne 0) {
                Fail "the release manifest's signature does not verify against the release key (nothing was installed)"
            }
            # The verified bytes, read once as UTF-8 text and searched for the exact strings (String.Contains: ordinal, no pattern).
            $text = [IO.File]::ReadAllText($manifest, (New-Object Text.UTF8Encoding($false)))
            $size = (Get-Item -LiteralPath $file).Length
            $entry = '{"target":"' + $target + '","file":"' + $name + '","size":' + $size + ',"sha256":"' + $got + '"}'
            if (-not $text.Contains('"version":"' + $Version + '"') -or -not $text.Contains($entry)) {
                Fail "the program is not the one the signed manifest of $Version names (nothing was installed)"
            }
        }
        else {
            $said = ''
            try { $said = [string]((& $file --version 2>$null) | Select-Object -First 1) } catch {}
            $words = @($said.Trim() -split '\s+')
            if ($words.Count -lt 2 -or $words[0] -ne 'Agora' -or $words[1] -ne $Version) {
                Fail "the program says it is $(if ($said) { $said } else { 'no version' }), not $Version (nothing was installed)"
            }
        }

        # ADR-0048 Amendment G: the release's desktop app (its setup; by default, t-8934), checked as the program was, before anything changes.
        # The setup's signature binds its bytes, not its version: from 0.3.63 the release's signed desktop manifest (ADR-0019 Amendment B)
        # names its size and SHA-256 for this version, and the setup must also say it is the version (its ProductVersion, inside those
        # signed bytes).
        $appSetup = ''
        $wantApp = ($DesktopMode -ne 'no')
        if ($wantApp -and (Test-Older $Version '0.3.61')) {
            if ($DesktopMode -eq 'yes') {
                Fail "$Version has no desktop app installers (releases carry them from 0.3.61; nothing was installed)"
            }
            Write-Host "note: $Version has no desktop app installers (releases carry them from 0.3.61): installing the program alone"
            $wantApp = $false
        }
        if ($wantApp) {
            $appFileName = "$Bin-desktop-windows-x64.setup.exe"
            $appUrl = "$base/download/v$Version/$appFileName"
            # Only a missing checksum means the optional app has not been published yet.
            $appChecksum = Join-Path $tmp "$appFileName.sha256"
            try { Get-Download -Uri "$appUrl.sha256" -OutFile $appChecksum }
            catch {
                if ($DesktopMode -ne 'auto' -or $_.Exception.Response.StatusCode -ne 404) {
                    Fail-Download $_ "$appUrl.sha256" $false
                }
                Write-Host "note: the release has no desktop app to download yet: installing the program alone"
                $wantApp = $false
            }
        }
        if ($wantApp) {
            $appSetup = Join-Path $tmp $appFileName
            Write-Host "Downloading the desktop app ($appFileName; -NoDesktop leaves it out)"
            try { Get-Download -Uri $appUrl -OutFile $appSetup }
            catch { Fail-Download $_ "$appUrl" $false }
            $appWant = (([string](Get-Content -Raw -LiteralPath $appChecksum)).Trim() -split '\s+')[0].ToLowerInvariant()
            $appGot = (Get-FileHash -Algorithm SHA256 -LiteralPath $appSetup).Hash.ToLowerInvariant()
            if ($appWant.Length -ne 64 -or $appWant -ne $appGot) {
                Fail "the desktop app's checksum does not match: the download is damaged or not the release (nothing was installed)"
            }
            if ($signed) {
                try { Get-Download -Uri "$appUrl.sig" -OutFile "$appSetup.sig" }
                catch { Fail-Download $_ "$appUrl.sig" $false }
                $p = Start-Process -FilePath $keygen.Source -NoNewWindow -Wait -PassThru `
                    -ArgumentList @('-Y', 'verify', '-f', "`"$signers`"", '-I', 'agora-release', '-n', 'file', '-s', "`"$appSetup.sig`"") `
                    -RedirectStandardInput $appSetup -RedirectStandardOutput (Join-Path $tmp 'aout.txt') -RedirectStandardError (Join-Path $tmp 'aerr.txt')
                if ($p.ExitCode -ne 0) {
                    Fail "the desktop app's release signature does not verify against the release key (nothing was installed)"
                }
                if (Test-Older $Version '0.3.63') {
                    Write-Host "Desktop app: checksum and release signature verified"
                }
                else {
                    $dmUrl = "$base/download/v$Version/$Bin-desktop-manifest.json"
                    $dm = Join-Path $tmp "$Bin-desktop-manifest.json"
                    foreach ($pair in @(@($dmUrl, $dm), @("$dmUrl.sig", "$dm.sig"))) {
                        try { Get-Download -Uri $pair[0] -OutFile $pair[1] }
                        catch { Fail-Download $_ "$($pair[0])" $false }
                    }
                    $p = Start-Process -FilePath $keygen.Source -NoNewWindow -Wait -PassThru `
                        -ArgumentList @('-Y', 'verify', '-f', "`"$signers`"", '-I', 'agora-release', '-n', 'agora-desktop-manifest', '-s', "`"$dm.sig`"") `
                        -RedirectStandardInput $dm -RedirectStandardOutput (Join-Path $tmp 'dout.txt') -RedirectStandardError (Join-Path $tmp 'derr.txt')
                    if ($p.ExitCode -ne 0) {
                        Fail "the desktop manifest's signature does not verify against the release key (nothing was installed)"
                    }
                    # The verified bytes, read once and searched for the exact strings, as the program's manifest is.
                    $dmText = [IO.File]::ReadAllText($dm, (New-Object Text.UTF8Encoding($false)))
                    $appSize = (Get-Item -LiteralPath $appSetup).Length
                    $appEntry = '{"system":"windows-x64","file":"' + $appFileName + '","size":' + $appSize + ',"sha256":"' + $appGot + '"}'
                    if (-not $dmText.Contains('"version":"' + $Version + '"') -or -not $dmText.Contains($appEntry)) {
                        Fail "the desktop app is not the one the signed desktop manifest of $Version names (nothing was installed)"
                    }
                    Write-Host "Desktop app: checksum, release signature and desktop manifest verified"
                }
            }
            else {
                Write-Warning "desktop app: only the checksum was checked (-Unsigned)"
            }
            $appSaid = ([string](Get-Item -LiteralPath $appSetup).VersionInfo.ProductVersion).Trim()
            if ($appSaid -ne $Version) {
                Fail "the desktop app's setup says it is $(if ($appSaid) { $appSaid } else { 'no version' }), not $Version (nothing was installed)"
            }
        }

        # Where it goes: -Dir; else over the copy already on PATH when it is in this user's profile (a login task runs that path);
        # else %LOCALAPPDATA%\Programs\agora.
        $previous = (Get-Command "$Bin.exe" -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source
        if (-not $Dir) {
            # Inside the profile folder, not one whose name only starts the same (C:\Users\bobby for C:\Users\bob, F2463).
            if ($previous -and $previous.StartsWith($env:USERPROFILE.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase)) {
                $Dir = Split-Path -Parent $previous
            }
            else {
                $Dir = Join-Path $env:LOCALAPPDATA "Programs\$Bin"
            }
        }
        try { New-Item -ItemType Directory -Force -Path $Dir | Out-Null }
        catch { Fail-InstallFolder }
        $dest = Join-Path $Dir "$Bin.exe"
        $oldVersion = ''
        if (Test-Path -LiteralPath $dest) {
            try { $oldVersion = ((& $dest --version 2>$null) -split '\s+')[-1] } catch {}
        }
        # The newest release older than the copy it would replace is not installed unless that version was named (as `agora update`).
        if (-not $named -and $oldVersion -and (Test-Older $Version $oldVersion)) {
            Fail "$Version is older than the $Bin $oldVersion installed in $Dir`: to install it anyway, pass -Version $Version"
        }
        # Copies renamed aside by earlier installs, gone once nothing runs them; and new copies an earlier install that stopped midway
        # left beside the program.
        Get-ChildItem -LiteralPath $Dir -Filter "$Bin.exe.new-*" -ErrorAction SilentlyContinue |
            ForEach-Object { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue }
        Get-ChildItem -LiteralPath $Dir -Filter "$Bin.exe.old-*" -ErrorAction SilentlyContinue |
            ForEach-Object { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue }
        # The new program is copied beside the old one first (same folder, so the last step is a rename on one disk). A running agora.exe
        # cannot be overwritten, but it can be renamed: it keeps running from its new name until it restarts. If the new one cannot be
        # put in its place, the old one is moved back, so the path a login task runs always holds a program.
        $stamp = [DateTime]::UtcNow.ToString('yyyyMMddHHmmss')
        $staged = "$dest.new-$stamp"
        try { Copy-Item -LiteralPath $file -Destination $staged -Force }
        catch { Fail-InstallFolder }
        $aside = ''
        if (Test-Path -LiteralPath $dest) {
            $aside = "$dest.old-$stamp"
            try { Move-Item -LiteralPath $dest -Destination $aside -Force }
            catch {
                Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue
                Fail "could not move the running $dest aside ($($_.Exception.Message)); nothing was changed"
            }
        }
        try { Move-Item -LiteralPath $staged -Destination $dest -Force }
        catch {
            if ($aside) { Move-Item -LiteralPath $aside -Destination $dest -Force -ErrorAction SilentlyContinue }
            Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue
            Fail "could not put the new program in place ($($_.Exception.Message)); the old one was left as it was"
        }
        $shown = (& $dest --version 2>$null)
        # Whether it knows its second name (below): by the version it says itself. One that says none that can be read is taken not to.
        $said = ([string]($shown | Select-Object -First 1) -split '\s+')[-1]
        $knowsSecond = $said -match '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$' -and -not (Test-Older $said $SecondSince)
        if (-not $shown) { $shown = $Version }
        Write-Host "Installed $dest ($shown)"
        # ADR-0188 (S3): the second name, wing.exe, renewed with the program. One that is neither the program replaced nor the new one
        # (compared by content: an unknown program is never run to ask) is another program's: left as it is, and named.
        $secondExe = Join-Path $Dir "$Second.exe"
        Get-ChildItem -LiteralPath $Dir -Filter "$Second.exe.old-*" -ErrorAction SilentlyContinue |
            ForEach-Object { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue }
        $ours = $true
        $elsewhere = $null
        if (Test-Path -LiteralPath $secondExe) {
            $known = @((Get-FileHash -Algorithm SHA256 -LiteralPath $dest).Hash)
            if ($aside -and (Test-Path -LiteralPath $aside)) { $known += (Get-FileHash -Algorithm SHA256 -LiteralPath $aside).Hash }
            $ours = $known -contains (Get-FileHash -Algorithm SHA256 -LiteralPath $secondExe).Hash
        }
        else {
            # A person's own `wing` elsewhere on PATH: ours could hide it, so none is made.
            $elsewhere = (Get-Command $Second -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source
        }
        if (-not $knowsSecond) {
            # None is made, nothing is said of it, and a wing.exe that is there stays as it is.
        }
        elseif ($elsewhere) {
            Write-Host "note: another program is named $Second ($elsewhere), so no second name was made; $Bin works the same"
        }
        elseif (-not $ours) {
            Write-Host "note: $secondExe is another program and was left as it is; $Bin works the same (if it is an earlier $($Bin)'s $Second.exe, delete it and run this installer again)"
        }
        else {
            $made = $true
            if (Test-Path -LiteralPath $secondExe) {
                # A running wing.exe cannot be replaced, but it can be renamed, as the program above.
                try { Move-Item -LiteralPath $secondExe -Destination "$secondExe.old-$stamp" -Force } catch { $made = $false }
            }
            if ($made) {
                try { New-Item -ItemType HardLink -Path $secondExe -Target $dest -ErrorAction Stop | Out-Null }
                catch {
                    try { Copy-Item -LiteralPath $dest -Destination $secondExe -Force -ErrorAction Stop } catch { $made = $false }
                }
            }
            if (-not $made) { Write-Host "note: $secondExe could not be made; $Bin works the same" }
        }
        if ($previous -and -not [string]::Equals($previous, $dest, [StringComparison]::OrdinalIgnoreCase)) {
            Write-Host "note: another $Bin is at $previous; whichever folder comes first in PATH wins"
        }

        # The user PATH, read and written without expanding it (a %VARIABLE% in it stays one).
        $pathNote = ''
        $envKey = $null
        $added = $false
        $onPath = $false
        try {
            $envKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
            $userPath = [string]$envKey.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            $parts = @($userPath -split ';' | Where-Object { $_ })
            $onPath = $parts | Where-Object { [Environment]::ExpandEnvironmentVariables($_).TrimEnd('\') -ieq $Dir.TrimEnd('\') }
            if (-not $onPath -and -not $NoModifyPath) {
                $envKey.SetValue('Path', (($parts + $Dir) -join ';'), [Microsoft.Win32.RegistryValueKind]::ExpandString)
                $added = $true
            }
        }
        catch {
            if (-not $NoModifyPath) { Write-Warning "Could not change your user PATH. Add $Dir to your user PATH by hand." }
        }
        finally { if ($null -ne $envKey) { $envKey.Close() } }
        if ($added) {
            # Tell open programs (Explorer, new terminals) that the environment changed.
            try {
                if (-not ('AgoraInstall.Env' -as [type])) {
                    Add-Type -Namespace AgoraInstall -Name Env -MemberDefinition @'
[DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
public static extern IntPtr SendMessageTimeout(IntPtr hWnd, uint Msg, UIntPtr wParam, string lParam, uint fuFlags, uint uTimeout, out UIntPtr lpdwResult);
'@
                }
                $r = [UIntPtr]::Zero
                [void][AgoraInstall.Env]::SendMessageTimeout([IntPtr]0xffff, 0x1A, [UIntPtr]::Zero, 'Environment', 2, 5000, [ref]$r)
            }
            catch {}
            Write-Host "Added $Dir to your user PATH"
            $pathNote = "Open a new terminal to use $Bin."
        }
        elseif (-not $onPath) {
            # PowerShell also treats typographic apostrophes as delimiters.
            $quoted = $dest -replace "['\u2018-\u201b]", '$0$0'
            $pathNote = "Run this command to open Agora:`n& '$quoted'"
        }
        if (-not (($env:Path -split ';') | Where-Object { $_.TrimEnd('\') -ieq $Dir.TrimEnd('\') })) { $env:Path = "$Dir;$env:Path" }

        # The release key for `agora update`, unless one is pinned already.
        # As agora finds it: AGORA_HOME, else HOME (Git for Windows and MSYS set it), else USERPROFILE.
        $home_ = if ($env:AGORA_HOME) { $env:AGORA_HOME } elseif ($env:HOME) { Join-Path $env:HOME ".$Bin" } else { Join-Path $env:USERPROFILE ".$Bin" }
        $keyFile = Join-Path $home_ 'release-key'
        if (Test-Path -LiteralPath $keyFile) {
            if ((Get-Content -Raw -LiteralPath $keyFile).Trim() -ne $ReleaseKey) {
                Write-Host "note: $keyFile holds another key than this installer's; it was left as it is"
            }
        }
        else {
            New-Item -ItemType Directory -Force -Path $home_ | Out-Null
            [IO.File]::WriteAllText($keyFile, "$ReleaseKey`n", (New-Object Text.UTF8Encoding($false)))
        }

        if ($appSetup) {
            # The setup installs for this user, into %LOCALAPPDATA%\Agora, without asking for administrator rights. Run silently it would
            # close a running app itself, so a running one is left alone here. No /R: it does not start the app.
            $appDir = Join-Path $env:LOCALAPPDATA $AppProduct
            $running = @(Get-Process -ErrorAction SilentlyContinue | Where-Object {
                    $path = $null
                    try { $path = $_.Path } catch {}
                    ($path -and [string]::Equals((Split-Path -Parent $path), $appDir, [StringComparison]::OrdinalIgnoreCase)) -or
                    $_.ProcessName -eq "$Bin-desktop"
                })
            if ($running.Count -gt 0) {
                Write-Warning ("the desktop app is running ($($running[0].ProcessName)), so it was left as it is: quit it, then run`n" +
                    "  & ([scriptblock]::Create((irm https://raw.githubusercontent.com/$Repo/main/install.ps1))) -Version $Version")
            }
            else {
                $p = Start-Process -FilePath $appSetup -ArgumentList '/S' -Wait -PassThru
                if ($p.ExitCode -ne 0) {
                    Fail "the desktop app's setup stopped (exit $($p.ExitCode)); $Bin is installed, the desktop app is not"
                }
                $appExe = @("$AppProduct.exe", "$Bin-desktop.exe") | ForEach-Object { Join-Path $appDir $_ } |
                    Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
                Write-Host "Installed the desktop app $(if ($appExe) { $appExe } else { $appDir }) ($Version); '$Bin desktop' opens it"
            }
        }

        if (Test-Path -LiteralPath (Join-Path $home_ 'machine.toml')) {
            $doService = $Service
            if (-not $Service -and -not $NoService -and [Environment]::UserInteractive) {
                try {
                    $answer = Read-Host "Start $Bin when you log in? [Y/n]"
                    $doService = ($answer -eq '' -or $answer -match '^(y|yes)$')
                }
                catch { $doService = $false }   # -NonInteractive: nobody to ask.
            }
            if ($doService) {
                # Idempotent: a login task set up already is left as it is (and never restarted).
                & $dest service install
                if ($LASTEXITCODE -ne 0) { Write-Warning "'$Bin service install' did not finish; run it again to see why" }
            }
            if ($oldVersion -eq $Version) { Write-Host "Agora $Version is up to date." }
            elseif ($oldVersion) {
                Write-Host "Updated Agora from $oldVersion to $Version."
                Write-Host "$Bin keeps running $oldVersion until it restarts ($Bin down, then $Bin). Your agents keep running either way."
            }
        }
        elseif ($onPath -or $added) {
            if ($NoService) { Write-Host "Next: run '$Bin' to set this machine up." }
            else { Write-Host "Next: run '$Bin' to set this machine up (it asks whether to start $Bin when you log in)." }
        }
        if ($pathNote) { Write-Host $pathNote }
    }
    finally {
        Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# The desktop app: yes (asked for: refused where it cannot be installed), no (left out) or auto (the default: installed where the release
# has one). An option beats AGORA_DESKTOP.
try {
    if ($Desktop -and $NoDesktop) { throw 'error: -Desktop and -NoDesktop together: choose one' }
    $DesktopMode = 'auto'
    if ($env:AGORA_DESKTOP -in @('1', 'yes', 'true')) { $DesktopMode = 'yes' }
    elseif ($env:AGORA_DESKTOP -in @('0', 'no', 'false')) { $DesktopMode = 'no' }
    if ($Desktop) { $DesktopMode = 'yes' }
    if ($NoDesktop) { $DesktopMode = 'no' }

    Install-AgoraRelease -Version $Version -Dir $Dir -NoModifyPath:$NoModifyPath -Service:$Service -NoService:$NoService -DesktopMode $DesktopMode -Unsigned:$Unsigned -BaseUrl $BaseUrl
}
catch {
    # Never exit the caller's shell when pasted, dot-sourced or piped to Invoke-Expression.
    if ($MyInvocation.MyCommand.CommandType -ne 'ExternalScript' -or $MyInvocation.InvocationName -eq '.' -or
        -not $_.Exception.Message.StartsWith('error: ')) { throw }
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
