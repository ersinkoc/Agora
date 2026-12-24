# Tests install.ps1's checks against a release host played by functions that shadow Invoke-WebRequest and Invoke-RestMethod, with real
# ssh-keygen signatures under a throw-away key (the PowerShell twin of scripts/test-install.sh): the program must be the version asked
# for (from 0.3.50 by the signed manifest, before by what the program says), the newest release older than the copy it replaces is
# installed only when its version was named, and where it goes is a full path (F2462) inside this user's profile (F2463). The
# release's desktop app is installed by default where there is one (t-8934; `-NoDesktop` leaves it out, `-Desktop` asks for it): the
# cases that are not about it run with AGORA_DESKTOP=0.
#
#   pwsh -NoProfile -File scripts/test-install.ps1
#   pwsh -NoProfile -File scripts/test-install.ps1 -Installer <path>   # another copy of install.ps1 (a change under review)
#
# Each case runs install.ps1 under Windows PowerShell 5.1 and under PowerShell 7 (whichever are here), in scratch folders only: HOME,
# AGORA_HOME, USERPROFILE and LOCALAPPDATA point into a temporary folder, -NoModifyPath and -NoService are always passed, and the user
# PATH in the registry is only read. Nothing is downloaded. Needs ssh-keygen with -Y (OpenSSH 8.1 or newer) and Windows PowerShell
# 5.1 (its C# compiler builds the stand-in programs). Prints one line per case and shell, and exits non-zero on a failure.

param([string]$Installer = (Join-Path (Split-Path -Parent $PSScriptRoot) 'install.ps1'))

$ErrorActionPreference = 'Stop'
$T = Join-Path ([IO.Path]::GetTempPath()) ('agora-test-install-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $T | Out-Null
# Every program started here starts in the scratch folder (PowerShell starts one in its own location), so nothing it writes beside
# itself lands in the checkout.
Push-Location -LiteralPath $T

function Skip([string]$why) {
    Write-Host "test-install: skipped ($why)"
    Pop-Location
    Remove-Item -LiteralPath $T -Recurse -Force
    exit 0
}
$keygen = (Get-Command ssh-keygen.exe -ErrorAction SilentlyContinue).Source
if (-not $keygen) { Skip 'no ssh-keygen' }
$probe = & $keygen -Y verify 2>&1 | Out-String
if ($probe -match 'option -- Y') { Skip 'no ssh-keygen with -Y' }
$legacy = (Get-Command powershell.exe -ErrorAction SilentlyContinue).Source
if (-not $legacy) { Skip 'no Windows PowerShell 5.1 to build the stand-in programs' }
$shells = @('powershell.exe')
$core = (Get-Command pwsh.exe -ErrorAction SilentlyContinue).Source
if ($core) { $shells += 'pwsh.exe' }

$utf8 = New-Object Text.UTF8Encoding($false)
$target = 'x86_64-pc-windows-msvc'
$name = "agora-$target.exe"

# Two keys: the one the installer under test trusts, and another whose signatures it must refuse.
foreach ($k in 'release', 'other') {
    $p = Start-Process -FilePath $keygen -NoNewWindow -Wait -PassThru -ArgumentList @('-q', '-t', 'ed25519', '-N', '""', '-f', "`"$T\$k`"", '-C', 'test')
    if ($p.ExitCode -ne 0) { throw "ssh-keygen could not make a test key" }
}
$pub = ((Get-Content -Raw -LiteralPath "$T\release.pub").Trim() -split ' ')[0..1] -join ' '

# The installer with the test key in place of the release key, and two repositories that do not exist (`latest` then falls back to the
# API, which the shadow answers; the installer's own first try at github.com gets a 404 or no network, and is passed by). The second,
# `squat`, answers only once a case writes $T\latest2 and publishes with -Squat: until then it is a repository with no release.
$underTest = Join-Path $T 'install.ps1'
$text = [IO.File]::ReadAllText($Installer, $utf8)
$keyLine = [regex]::Match($text, "(?m)^\s*\`$ReleaseKey = '[^']*'")
$reposLine = [regex]::Match($text, '(?m)^\s*\$Repos = @\([^)]*\)')
if (-not $keyLine.Success -or -not $reposLine.Success) { throw "install.ps1 no longer sets `$ReleaseKey and `$Repos where this test expects" }
$text = $text.Replace($keyLine.Value, "    `$ReleaseKey = 'agora-release $pub'").Replace($reposLine.Value, "    `$Repos = @('agora-test/fake', 'agora-test/squat')")
[IO.File]::WriteAllText($underTest, $text, $utf8)

# The host: a download is the file of that name under host\<tag>\; the API's `latest` answers the tag in $T\latest.
$hostDir = Join-Path $T 'host'
$hostDir2 = Join-Path $T 'host2'
$prelude = Join-Path $T 'prelude.ps1'
[IO.File]::WriteAllText($prelude, @"
function Invoke-WebRequest {
    [CmdletBinding()]
    param([string]`$Uri, [string]`$OutFile, [string]`$Method, [switch]`$UseBasicParsing, [int]`$MaximumRedirection, [switch]`$PassThru)
    `$parts = `$Uri.Split('/')
    `$root = if (`$Uri -match '/agora-test/squat/') { '$hostDir2' } else { '$hostDir' }
    `$f = Join-Path `$root (Join-Path `$parts[-2] `$parts[-1])
    if (Test-Path -LiteralPath "`$f.offline") { throw [Net.WebException]::new("connection interrupted", [Net.WebExceptionStatus]::ConnectFailure) }
    if (-not (Test-Path -LiteralPath `$f)) {
        `$missing = [Exception]::new("404 Not Found: `$Uri")
        `$missing | Add-Member NoteProperty Response ([pscustomobject]@{ StatusCode = 404 })
        throw `$missing
    }
    if (`$Method -eq 'Head') { return }
    Copy-Item -LiteralPath `$f -Destination `$OutFile -Force
}
function Invoke-RestMethod {
    param([string]`$Uri, [switch]`$UseBasicParsing, [int]`$MaximumRedirection)
    `$latest = if (`$Uri -match '/agora-test/squat/') { '$T\latest2' } else { '$T\latest' }
    [pscustomobject]@{ tag_name = 'v' + ([IO.File]::ReadAllText(`$latest).Trim()) }
}
# The processes the installer sees when it looks for a running desktop app: none, or a running app (AGORA_TEST_APP_RUNNING), never
# this machine's own.
function Get-Process {
    [CmdletBinding()]
    param()
    if (`$env:AGORA_TEST_APP_RUNNING) {
        [pscustomobject]@{ ProcessName = 'agora-desktop'; Path = (Join-Path `$env:LOCALAPPDATA 'Agora\agora-desktop.exe') }
    }
}
# A machine whose ssh-keygen cannot check signatures (AGORA_TEST_NO_KEYGEN): the installer must not find one.
if (`$env:AGORA_TEST_NO_KEYGEN) {
    function Get-Command {
        [CmdletBinding()]
        param([Parameter(Position = 0)][string[]]`$Name, [System.Management.Automation.CommandTypes]`$CommandType)
        if (`$Name -contains 'ssh-keygen.exe') { return }
        Microsoft.PowerShell.Core\Get-Command @PSBoundParameters
    }
}
"@, $utf8)

# Stand-in programs, built once each by Windows PowerShell's C# compiler (its module cache kept in the scratch folder).
$built = @{}
function Build-Exe([string]$key, [string]$source) {
    if (-not $built.ContainsKey($key)) {
        $exe = Join-Path $T "$key.exe"
        $cs = Join-Path $T "$key.cs"
        [IO.File]::WriteAllText($cs, $source, $utf8)
        $saved = $env:LOCALAPPDATA
        try {
            $env:LOCALAPPDATA = Join-Path $T 'build'
            & $legacy -NoProfile -NonInteractive -Command "Add-Type -Path '$cs' -OutputAssembly '$exe' -OutputType ConsoleApplication"
        }
        finally { $env:LOCALAPPDATA = $saved }
        if (-not (Test-Path -LiteralPath $exe)) { throw "could not build a stand-in program" }
        $built[$key] = $exe
    }
    $built[$key]
}
# A program that prints "Agora <version>".
function Get-Program([string]$says) {
    Build-Exe "says-$says" "class P { static void Main() { System.Console.WriteLine(`"Agora $says`"); } }"
}
# A desktop app setup whose version resource says $says; run with /S it puts itself in %LOCALAPPDATA%\Agora as the app.
function Get-Setup([string]$says) {
    Build-Exe "setup-$says" @"
using System.IO;
[assembly: System.Reflection.AssemblyInformationalVersion("$says")]
[assembly: System.Reflection.AssemblyFileVersion("$says.0")]
class P {
    static int Main(string[] a) {
        if (a.Length != 1 || a[0] != "/S") { return 2; }
        string d = Path.Combine(System.Environment.GetEnvironmentVariable("LOCALAPPDATA"), "Agora");
        Directory.CreateDirectory(d);
        File.Copy(System.Reflection.Assembly.GetExecutingAssembly().Location, Path.Combine(d, "agora-desktop.exe"), true);
        return 0;
    }
}
"@
}
function Get-Sha([string]$path) { (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant() }
function Sign([string]$file, [string]$namespace, [string]$key = 'release') {
    # ssh-keygen asks before it replaces a signature; a file published again is signed afresh.
    Remove-Item -LiteralPath "$file.sig" -Force -ErrorAction SilentlyContinue
    $p = Start-Process -FilePath $keygen -NoNewWindow -Wait -PassThru -RedirectStandardError "$T\sign-err.txt" `
        -ArgumentList @('-q', '-Y', 'sign', '-f', "`"$T\$key`"", '-n', $namespace, "`"$file`"")
    if ($p.ExitCode -ne 0) { throw "ssh-keygen could not sign $file" }
}
function Test-Older([string]$a, [string]$b) { [version]$a -lt [version]$b }

# Publishes under tag v$version a program that says $says, its checksum and signature, and (from 0.3.50, or when $manifestVersion is
# given) a signed manifest naming $manifestVersion (default $version) with that program's size and SHA-256 ($manifestSha instead).
function Publish([string]$version, [string]$says, [string]$manifestVersion = '', [string]$manifestSha = '', [string]$key = 'release', [switch]$Squat) {
    $root = if ($Squat) { $hostDir2 } else { $hostDir }
    $d = Join-Path $root "v$version"
    Remove-Item -LiteralPath $d -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Path $d | Out-Null
    $f = Join-Path $d $name
    Copy-Item -LiteralPath (Get-Program $says) -Destination $f
    [IO.File]::WriteAllText("$f.sha256", "$(Get-Sha $f)  $name`n", $utf8)
    Sign $f 'file' $key
    if ($manifestVersion -or -not (Test-Older $version '0.3.50')) {
        $mv = if ($manifestVersion) { $manifestVersion } else { $version }
        $ms = if ($manifestSha) { $manifestSha } else { Get-Sha $f }
        $size = (Get-Item -LiteralPath $f).Length
        $m = Join-Path $d 'agora-manifest.json'
        [IO.File]::WriteAllText($m, ('{"format":1,"version":"' + $mv + '","channel":"stable","published_ms":5,"targets":[{"target":"' +
                $target + '","file":"' + $name + '","size":' + $size + ',"sha256":"' + $ms + '"}]}' + "`n"), $utf8)
        Sign $m 'agora-release-manifest' $key
    }
}

# Publishes under tag v$version the desktop app's setup, whose version resource says $says, its checksum (or $sha) and its signature.
function Publish-Desktop([string]$version, [string]$says, [string]$sha = '', [string]$key = 'release') {
    $f = Join-Path $hostDir "v$version\agora-desktop-windows-x64.setup.exe"
    Copy-Item -LiteralPath (Get-Setup $says) -Destination $f -Force
    $s = if ($sha) { $sha } else { Get-Sha $f }
    [IO.File]::WriteAllText("$f.sha256", "$s  agora-desktop-windows-x64.setup.exe`n", $utf8)
    Sign $f 'file' $key
}

# Writes and signs the desktop manifest of tag v$version (ADR-0019 Amendment B) from the installers in its folder, with the release's
# own script; $tag names another version in it, $namespace another signature namespace, and $append changes it after it is signed.
$node = (Get-Command node.exe -ErrorAction SilentlyContinue).Source
function Publish-DesktopManifest([string]$version, [string]$tag = "v$version", [string]$namespace = 'agora-desktop-manifest', [switch]$append) {
    $d = Join-Path $hostDir "v$version"
    & $node (Join-Path (Split-Path -Parent $PSScriptRoot) 'scripts\desktop-manifest.mjs') $d $tag 5 | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "desktop-manifest.mjs could not write the manifest of $tag" }
    $m = Join-Path $d 'agora-desktop-manifest.json'
    Sign $m $namespace
    if ($append) { [IO.File]::AppendAllText($m, ' ') }
}

# A release host that redirects, for the cases that run the real Invoke-WebRequest (install.ps1 follows the redirects itself on
# Windows PowerShell 5.1, which would follow one to plain http without a word): node serves host\<tag>\<file> over https on
# loopback with a certificate made here for the run and trusted only by those cases' prelude (never put in a certificate store), and
# the same files over plain http. /good/ reaches a file over five https redirects, /http/ sends it to the plain server (with a user and
# a token in the address, which a refusal must not repeat), /loop/ over six.
$tlsPort = $null
$tlsHost = $null
if ($node) {
    try {
        $rsa = [Security.Cryptography.RSA]::Create(2048)
        $csr = [Security.Cryptography.X509Certificates.CertificateRequest]::new('CN=127.0.0.1', $rsa,
            [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pkcs1)
        $san = [Security.Cryptography.X509Certificates.SubjectAlternativeNameBuilder]::new()
        $san.AddIpAddress([Net.IPAddress]::Loopback)
        $csr.CertificateExtensions.Add($san.Build())
        $cert = $csr.CreateSelfSigned([DateTimeOffset]::Now.AddMinutes(-5), [DateTimeOffset]::Now.AddDays(1))
        [IO.File]::WriteAllBytes("$T\tls.pfx", $cert.Export([Security.Cryptography.X509Certificates.X509ContentType]::Pfx, 'test'))
        [IO.File]::WriteAllText("$T\redirect-host.mjs", @'
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer as http } from 'node:http';
import { createServer as https } from 'node:https';
import { join } from 'node:path';
const [root, pfx, portFile] = process.argv.slice(2);
const serve = (res, tag, file) => {
  const f = join(root, tag, file);
  if (!/^v[0-9.]+$/.test(tag) || !/^[A-Za-z0-9._-]+$/.test(file) || !existsSync(f)) { res.writeHead(404); return res.end(); }
  res.writeHead(200); res.end(readFileSync(f));
};
const files = (url) => /^\/files\/([^/]+)\/([^/?]+)/.exec(url);
const plain = http((req, res) => { const m = files(req.url); if (m) return serve(res, m[1], m[2]); res.writeHead(404); res.end(); });
plain.listen(0, '127.0.0.1', () => {
  const hp = plain.address().port;
  const secure = https({ pfx: readFileSync(pfx), passphrase: 'test' }, (req, res) => {
    const go = (to) => { res.writeHead(302, { location: to }); res.end('moved'); };
    let m = files(req.url);
    if (m) return serve(res, m[1], m[2]);
    m = /^\/(good|http|loop)\/releases\/download\/([^/]+)\/([^/?]+)/.exec(req.url);
    if (m) {
      const [, how, tag, file] = m;
      if (how === 'http') return go(`http://user:pw@127.0.0.1:${hp}/files/${tag}/${file}?token=secret`);
      return go(`/hop/${how === 'good' ? 4 : 5}/${tag}/${file}?sig=x`);
    }
    m = /^\/hop\/(\d+)\/([^/]+)\/([^/?]+)/.exec(req.url);
    if (m) { const n = Number(m[1]); return go(n > 1 ? `/hop/${n - 1}/${m[2]}/${m[3]}?sig=x` : `/files/${m[2]}/${m[3]}`); }
    res.writeHead(404); res.end();
  });
  secure.listen(0, '127.0.0.1', () => writeFileSync(portFile, String(secure.address().port)));
});
'@, $utf8)
        New-Item -ItemType Directory -Force -Path $hostDir | Out-Null
        $tlsHost = Start-Process -FilePath $node -PassThru -WindowStyle Hidden -ArgumentList @("`"$T\redirect-host.mjs`"", "`"$hostDir`"", "`"$T\tls.pfx`"", "`"$T\tls.port`"")
        for ($i = 0; $i -lt 100 -and -not (Test-Path -LiteralPath "$T\tls.port"); $i++) { Start-Sleep -Milliseconds 100 }
        if (Test-Path -LiteralPath "$T\tls.port") { $tlsPort = [IO.File]::ReadAllText("$T\tls.port").Trim() }
    }
    catch { $tlsPort = $null }
}
# Their prelude: the real Invoke-WebRequest, trusting the run's certificate in that process only (5.1 through .NET's callback, 7
# through the cmdlet's own switch), and no running desktop app.
$preludeReal = Join-Path $T 'prelude-real.ps1'
[IO.File]::WriteAllText($preludeReal, @'
if ($PSVersionTable.PSVersion.Major -lt 6) {
    Add-Type -TypeDefinition 'using System.Net; public static class TrustRun { public static void On() { ServicePointManager.ServerCertificateValidationCallback = (s, c, ch, e) => true; } }'
    [TrustRun]::On()
}
else {
    function Invoke-WebRequest {
        [CmdletBinding()]
        param([string]$Uri, [string]$OutFile, [string]$Method, [switch]$UseBasicParsing, [int]$MaximumRedirection, [switch]$PassThru)
        Microsoft.PowerShell.Utility\Invoke-WebRequest @PSBoundParameters -SkipCertificateCheck
    }
}
function Get-Process { [CmdletBinding()] param() }
'@, $utf8)

$failures = 0
# Copy-Item of a program that something else may still hold for a moment on Windows (a virus scanner reading a file just written, or the
# end of a process that ran it: "The process cannot access the file because it is being used by another process"). Any error is tried
# again, at most 20 times 250 ms apart (5 s), and the last one is thrown, so a copy that can never work fails as it did, 5 s later.
function Copy-WithRetry([string]$from, [string]$to) {
    for ($try = 1; ; $try++) {
        try {
            Copy-Item -LiteralPath $from -Destination $to -ErrorAction Stop
            return
        }
        catch {
            if ($try -ge 20) { throw }
            Start-Sleep -Milliseconds 250
        }
    }
}
# Runs the installer under $shell in a fresh scratch tree with an installed copy that says $old (none when empty) in $run\dir, and
# the arguments in $extra (-Dir $run\dir unless $noDir). $setup runs first, in this process, with the tree's root as its argument.
function Install-Case([string]$shell, [string]$old, [string[]]$extra, [switch]$noDir, [scriptblock]$setup) {
    # Give each case its own folder. A just-run executable can still be locked when the next case starts.
    $script:run = Join-Path $T ([Guid]::NewGuid().ToString('N'))
    $r = $script:run
    $script:app = Join-Path $r 'local\Agora\agora-desktop.exe'
    foreach ($sub in 'dir', 'home', 'agora', 'profile', 'local', 'cwd') { New-Item -ItemType Directory -Force -Path (Join-Path $r $sub) | Out-Null }
    if ($old) { Copy-WithRetry (Get-Program $old) (Join-Path $r 'dir\agora.exe') }
    $saved = @{}
    foreach ($v in 'HOME', 'AGORA_HOME', 'USERPROFILE', 'LOCALAPPDATA', 'AGORA_INSTALL_DIR', 'AGORA_VERSION', 'AGORA_DESKTOP', 'AGORA_TEST_NO_KEYGEN',
        'AGORA_TEST_APP_RUNNING', 'Path') {
        $saved[$v] = [Environment]::GetEnvironmentVariable($v, 'Process')
    }
    try {
        $env:HOME = "$r\home"; $env:AGORA_HOME = "$r\agora"; $env:USERPROFILE = "$r\profile"; $env:LOCALAPPDATA = "$r\local"
        $env:AGORA_INSTALL_DIR = $null
        $env:AGORA_DESKTOP = '0'   # the desktop app is left out unless a case asks for it (the script's default is to install it)
        if ($setup) { & $setup $r }
        $args_ = @('-NoModifyPath', '-NoService') + $extra
        if (-not $noDir) { $args_ = @('-Dir', "$r\dir") + $args_ }
        # Parameter names as they are, values quoted.
        $quoted = ($args_ | ForEach-Object { if ($_ -match '^-[A-Za-z]+$') { $_ } else { "'" + ($_ -replace "'", "''") + "'" } }) -join ' '
        # After the install, in the same session: the first PATH entry and where `agora` resolves from another folder.
        $after = "`"PATH0=`$((`$env:Path -split ';')[0])`"; Set-Location '$T'; `"WHERE=`$((cmd /c 'where agora' 2>`$null | Select-Object -First 1))`""
        $out = & $shell -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command `
            "Set-Location '$r\cwd'; . '$prelude'; & '$underTest' $quoted; `$code = if (`$?) { 0 } else { 1 }; $after; exit `$code" 2>&1
        $script:code = $LASTEXITCODE
        $script:out = @($out | ForEach-Object { "$_" })
    }
    finally {
        foreach ($v in $saved.Keys) { [Environment]::SetEnvironmentVariable($v, $saved[$v], 'Process') }
    }
}
function Get-Says([string]$exe) { if (Test-Path -LiteralPath $exe) { [string](& $exe --version | Select-Object -First 1) } else { 'none' } }
function Expect([string]$case, [string]$want, [string]$installedWant, [string]$exe = (Join-Path $script:run 'dir\agora.exe')) {
    $got = Get-Says $exe
    $ok = (($want -eq 'ok' -and $script:code -eq 0) -or ($want -eq 'refused' -and $script:code -ne 0)) -and $got -eq $installedWant
    if ($ok) { Write-Host "ok   [$shell] $case" }
    else {
        Write-Host "FAIL [$shell] $case`: exit $($script:code), installed '$got' (wanted $want, '$installedWant')"
        $script:out | ForEach-Object { Write-Host "     $_" }
        $script:failures++
    }
}
function Expect-App([string]$case, [string]$exe, [string]$wanted) {
    $got = if (Test-Path -LiteralPath $exe) { ([string](Get-Item -LiteralPath $exe).VersionInfo.ProductVersion).Trim() } else { 'none' }
    if ($got -eq $wanted) { Write-Host "ok   [$shell] $case" }
    else {
        Write-Host "FAIL [$shell] $case`: the app says '$got', wanted '$wanted'"
        $script:out | ForEach-Object { Write-Host "     $_" }
        $script:failures++
    }
}
# Whether the output holds $wanted, whatever the console wrapped it at (lines joined, spacing and colour codes dropped).
function Expect-Text([string]$case, [string]$wanted) {
    $flat = { param($s) ($s -replace "\x1b\[[0-9;]*m", '') -replace '\s+', '' }
    if ((& $flat ($script:out -join ' ')).Contains((& $flat $wanted))) { Write-Host "ok   [$shell] $case" }
    else {
        Write-Host "FAIL [$shell] $case`: not in the output: $wanted"
        $script:out | ForEach-Object { Write-Host "     $_" }
        $script:failures++
    }
}
function Expect-Line([string]$case, [string]$prefix, [string]$wanted) {
    $line = @($script:out | Where-Object { $_.StartsWith($prefix) } | Select-Object -Last 1)
    $got = if ($line) { $line[0].Substring($prefix.Length) } else { '' }
    if ($got -ieq $wanted) { Write-Host "ok   [$shell] $case" }
    else { Write-Host "FAIL [$shell] $case`: '$got', wanted '$wanted'"; $script:failures++ }
}

try {
    foreach ($shell in $shells) {
        if ($tlsPort) {
            Publish 0.3.51 0.3.51
            $shadowed = $prelude
            $prelude = $preludeReal
            try {
                Install-Case $shell '' @('-Version', '0.3.51', '-BaseUrl', "https://127.0.0.1:$tlsPort/good/releases")
                Expect 'the real download over five https redirects installs' ok 'Agora 0.3.51'
                Install-Case $shell '' @('-Version', '0.3.51', '-BaseUrl', "https://127.0.0.1:$tlsPort/http/releases")
                Expect 'a download redirected to plain http is refused' refused none
                Expect-Text 'the refusal says why' 'the download was sent to an address that is not https'
                if (($script:out -join ' ') -match 'secret|user:pw') { Write-Host "FAIL [$shell] the refusal repeats the address's user or token"; $script:failures++ }
                Install-Case $shell '' @('-Version', '0.3.51', '-BaseUrl', "https://127.0.0.1:$tlsPort/loop/releases")
                Expect 'a download redirected six times is refused' refused none
                Expect-Text 'the refusal counts the redirects' 'the download was redirected more than 5 times'
            }
            finally { $prelude = $shadowed }
        }
        else { Write-Host "skip [$shell] the real download's redirects (no node, or no certificate for the run)" }
        # The first address is https as well: -BaseUrl with plain http is refused before anything is asked for.
        Install-Case $shell '' @('-Version', '0.3.51', '-BaseUrl', 'http://127.0.0.1:9/releases')
        Expect '-BaseUrl over plain http is refused' refused none
        Expect-Text '-BaseUrl over plain http says it must be https' '-BaseUrl is an https:// address'
        Publish 0.3.51 0.3.51
        Install-Case $shell '' @('-Version', '0.3.51')
        Expect 'a signed release with its manifest installs' ok 'Agora 0.3.51'
        # A command the person can paste, even in a folder with spaces and a single quote.
        Install-Case $shell '' @('-Version', '0.3.51', '-Dir', "Sam's tools") -noDir
        $program = Join-Path $script:run "cwd\Sam's tools\agora.exe"
        Expect 'the quoted folder installs' ok 'Agora 0.3.51' $program
        $command = "& '" + $program.Replace("'", "''") + "'"
        Expect-Text 'the opening command is ready to copy' "Run this command to open Agora: $command"
        if (($script:out -join ' ') -match "Next: run 'agora'") { Write-Host "FAIL [$shell] contradictory PATH advice"; $script:failures++ }
        Install-Case $shell '0.3.51' @('-Version', '0.3.51') -setup { param($r) Set-Content "$r\agora\machine.toml" '# set up' }
        Expect-Text 'reinstalling says it is up to date' 'is up to date'
        Install-Case $shell '0.3.50' @('-Version', '0.3.51') -setup { param($r) Set-Content "$r\agora\machine.toml" '# set up' }
        Expect-Text 'installing over a set-up copy says it was updated' 'Updated'
        Install-Case $shell '' @('-Version', '0.3.99999')
        Expect 'an unknown version installs nothing' refused none
        Expect-Text 'a missing version has a next step' 'Check -Version, or leave it out for the newest'
        $lost = Join-Path $hostDir "v0.3.51\$name.offline"
        Set-Content -LiteralPath $lost -Value 'offline'
        try {
            Install-Case $shell '' @('-Version', '0.3.51')
            Expect 'a lost connection installs nothing' refused none
            Expect-Text 'a connection failure has a next step' 'internet connection'
            Expect-Text 'the underlying error stays' 'connection interrupted'
            if (($script:out -join ' ') -match '-BaseUrl') { Write-Host "FAIL [$shell] no custom address was given"; $script:failures++ }
            Install-Case $shell '' @('-Version', '0.3.51', '-BaseUrl', 'https://example.test/releases')
            Expect-Text 'a custom release address can be checked' '-BaseUrl'
        }
        finally { Remove-Item -LiteralPath $lost }
        # The stand-in is the only object a write can reach. Keep -NoModifyPath on every actual install.
        $original = $underTest
        $open = '[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey(''Environment'', $true)'
        if (-not $text.Contains($open)) { throw 'could not substitute the test registry' }
        $fake = @'
[pscustomobject]@{}
        $envKey | Add-Member ScriptMethod GetValue { '' }
        $envKey | Add-Member ScriptMethod SetValue { throw 'mock PATH write refused' }
        $envKey | Add-Member ScriptMethod Close {}
        $NoModifyPath = $false
'@
        try {
            $underTest = Join-Path $T 'path-failure.ps1'
            [IO.File]::WriteAllText($underTest, $text.Replace($open, $fake), $utf8)
            Install-Case $shell '' @('-Version', '0.3.51')
            Expect 'a refused PATH write leaves a working install' ok 'Agora 0.3.51'
            Expect-Text 'a refused PATH write says what to add' 'to your user PATH by hand'
            if (($script:out -join ' ') -match 'Added .* to your user PATH') { Write-Host "FAIL [$shell] a refused PATH write claimed success"; $script:failures++ }
        }
        finally { $underTest = $original }
        # A direct -File refusal has no PowerShell source dump. Iex must return control to the caller.
        $refusal = & $shell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $underTest -BaseUrl 'bad' -NoModifyPath -NoService -NoDesktop 2>&1
        if ($LASTEXITCODE -ne 1 -or @($refusal).Count -ne 1 -or "$refusal" -notmatch 'error: -BaseUrl') {
            Write-Host "FAIL [$shell] expected one error line and exit 1, got $refusal"; $script:failures++
        }
        $continued = & $shell -NoProfile -NonInteractive -Command "`$env:AGORA_BASE_URL='bad'; try { [IO.File]::ReadAllText('$underTest') | iex } catch { 'caught' }; 'still here'" 2>&1
        if (($continued -join ' ') -notmatch 'caught still here') { Write-Host "FAIL [$shell] iex did not return after a refusal"; $script:failures++ }
        # ADR-0188 (S3): the second name wing.exe is the program too; an install over an earlier one renews it; another program's
        # wing.exe is left as it is, and named.
        # Made only beside a program that knows it: one that says it is 0.3.99 or newer, compared as numbers.
        foreach ($v in '0.3.99', '0.3.100', '0.4.0', '1.0.0') {
            Publish $v $v
            Install-Case $shell '' @('-Version', $v)
            Expect "$v`: the install makes the second name wing.exe, the program" ok "Agora $v" (Join-Path $script:run 'dir\wing.exe')
        }
        Publish 0.3.98 0.3.98
        Install-Case $shell '' @('-Version', '0.3.98')
        Expect '0.3.98 installs' ok 'Agora 0.3.98'
        Expect '0.3.98 does not know wing.exe: none is made' ok none (Join-Path $script:run 'dir\wing.exe')
        Install-Case $shell '0.3.99' @('-Version', '0.3.98') -setup { param($r) Copy-Item -LiteralPath "$r\dir\agora.exe" -Destination "$r\dir\wing.exe" }
        Expect '0.3.98 beside a wing.exe that is there: it stays as it is' ok 'Agora 0.3.99' (Join-Path $script:run 'dir\wing.exe')
        Publish 0.3.100 unreadable
        Install-Case $shell '' @('-Version', '0.3.100')
        Expect 'a program that says no version installs' ok 'Agora unreadable'
        Expect 'a program that says no version: no second name is made' ok none (Join-Path $script:run 'dir\wing.exe')
        Publish 0.3.51 0.3.99-preview.1 0.3.51
        Install-Case $shell '' @('-Version', '0.3.51')
        Expect 'a preview of 0.3.99 knows wing.exe too' ok 'Agora 0.3.99-preview.1' (Join-Path $script:run 'dir\wing.exe')
        Publish 0.3.51 0.3.51
        Install-Case $shell '0.3.40' @('-Version', '0.3.99') -setup { param($r) Copy-Item -LiteralPath "$r\dir\agora.exe" -Destination "$r\dir\wing.exe" }
        Expect 'an install over an earlier one renews its wing.exe' ok 'Agora 0.3.99' (Join-Path $script:run 'dir\wing.exe')
        Install-Case $shell '' @('-Version', '0.3.99') -setup { param($r) Set-Content -LiteralPath "$r\dir\wing.exe" -Value 'another program' }
        Expect-Text "another program's wing.exe is left as it is, and named" "is another program and was left as it is"
        $kept = Get-Content -LiteralPath (Join-Path $script:run 'dir\wing.exe') -Raw
        if ($kept.Trim() -ne 'another program') { Write-Host "FAIL [$shell] another program's wing.exe was changed"; $script:failures++ }
        # Another program's wing elsewhere on PATH: ours could hide it, so none is made, and it is named.
        Install-Case $shell '' @('-Version', '0.3.99') -setup { param($r) Set-Content -LiteralPath "$r\cwd\wing.cmd" -Value '@echo theirs'; $env:Path = "$env:Path;$r\cwd" }
        Expect-Text "another program's wing elsewhere on PATH is named" 'so no second name was made'
        if (Test-Path -LiteralPath (Join-Path $script:run 'dir\wing.exe')) { Write-Host "FAIL [$shell] a second name was made although another program has it"; $script:failures++ }

        $genuine = Get-Sha (Join-Path $hostDir "v0.3.51\$name")
        Publish 0.3.51 0.3.40 0.3.51 $genuine
        Install-Case $shell '' @('-Version', '0.3.51')
        Expect "from 0.3.50, a signed program that is not the manifest's is refused" refused none

        Publish 0.3.52 0.3.52 0.3.40
        Install-Case $shell '' @('-Version', '0.3.52')
        Expect 'a signed manifest of another version is refused' refused none

        Publish 0.3.53 0.3.53
        [IO.File]::AppendAllText((Join-Path $hostDir 'v0.3.53\agora-manifest.json'), ' ')
        Install-Case $shell '' @('-Version', '0.3.53')
        Expect 'a manifest changed after it was signed is refused' refused none

        Publish 0.3.54 0.3.54 '' ('0' * 64)
        Install-Case $shell '' @('-Version', '0.3.54')
        Expect "a manifest whose SHA-256 is another program's is refused" refused none

        Publish 0.3.55 0.3.55
        [IO.File]::WriteAllText((Join-Path $hostDir "v0.3.55\$name.sha256"), ('1' * 64) + "  $name`n", $utf8)
        Install-Case $shell '' @('-Version', '0.3.55')
        Expect 'a program whose checksum does not match is refused' refused none

        Publish 0.3.56 0.3.56 '' '' 'other'
        Install-Case $shell '' @('-Version', '0.3.56')
        Expect 'a program signed with another key is refused' refused none

        Publish 0.3.49 0.3.40
        Install-Case $shell '' @('-Version', '0.3.49')
        Expect 'before 0.3.50, a signed program that says another version is refused' refused none

        Publish 0.3.49 0.3.49
        Install-Case $shell '' @('-Version', '0.3.49')
        Expect 'before 0.3.50, a signed program that says its version installs' ok 'Agora 0.3.49'

        Publish 0.3.9 0.3.9
        [IO.File]::WriteAllText("$T\latest", '0.3.9', $utf8)
        Install-Case $shell 0.3.10 @()
        Expect 'the newest, older than the copy it replaces (0.3.9 < 0.3.10), is refused' refused 'Agora 0.3.10'
        Install-Case $shell 0.3.10 @('-Version', '0.3.9')
        Expect 'the same version named with -Version installs' ok 'Agora 0.3.9'
        Install-Case $shell 0.3.10 @() -setup { $env:AGORA_VERSION = '0.3.9' }
        Expect 'named through AGORA_VERSION installs' ok 'Agora 0.3.9'

        Publish 0.3.10 0.3.10
        [IO.File]::WriteAllText("$T\latest", '0.3.10', $utf8)
        Install-Case $shell 0.3.9 @()
        Expect 'the newest, newer than the copy it replaces (0.3.10 > 0.3.9), installs' ok 'Agora 0.3.10'

        # Two repositories: the second serves a higher release signed by another key (a stranger's repository at the new address). It is
        # passed by and the first one's release installs; when both serve what the key refuses, nothing is installed.
        Publish 0.3.70 0.3.70
        Publish 0.3.99 0.3.99 '' '' 'other' -Squat
        [IO.File]::WriteAllText("$T\latest", '0.3.70', $utf8)
        [IO.File]::WriteAllText("$T\latest2", '0.3.99', $utf8)
        Install-Case $shell '' @()
        Expect 'a repository that serves a higher release signed by another key is passed by' ok 'Agora 0.3.70'
        Publish 0.3.70 0.3.70 '' '' 'other'
        Install-Case $shell '' @()
        Expect 'when every repository serves a release the key refuses, nothing is installed' refused none
        Remove-Item -LiteralPath "$T\latest2" -Force
        Remove-Item -LiteralPath (Join-Path $hostDir2 'v0.3.99') -Recurse -Force
        [IO.File]::WriteAllText("$T\latest", '0.3.10', $utf8)

        # The other order (t-10750): the first repository serves a higher release signed by another key (a squatter at the address
        # asked first) and the second a valid one. The first is passed by and the second's release installs; when both are forged,
        # nothing is installed.
        Publish 0.3.99 0.3.99 '' '' 'other'
        Publish 0.3.71 0.3.71 -Squat
        [IO.File]::WriteAllText("$T\latest", '0.3.99', $utf8)
        [IO.File]::WriteAllText("$T\latest2", '0.3.71', $utf8)
        Install-Case $shell '' @()
        Expect 'a first repository that serves a higher release signed by another key is passed by for the second' ok 'Agora 0.3.71'
        Publish 0.3.71 0.3.71 '' '' 'other' -Squat
        Install-Case $shell '' @()
        Expect 'when the first and the second repository are both forged, nothing is installed' refused none
        Remove-Item -LiteralPath "$T\latest2" -Force
        Remove-Item -LiteralPath (Join-Path $hostDir2 'v0.3.71') -Recurse -Force
        Remove-Item -LiteralPath (Join-Path $hostDir 'v0.3.99') -Recurse -Force
        [IO.File]::WriteAllText("$T\latest", '0.3.10', $utf8)

        # No ssh-keygen that checks signatures: refused unless -Unsigned, and then the program must still say the version asked for.
        Publish 0.3.51 0.3.51
        Install-Case $shell '' @('-Version', '0.3.51') -setup { $env:AGORA_TEST_NO_KEYGEN = '1' }
        Expect 'without ssh-keygen, and without -Unsigned, nothing is installed' refused none
        Install-Case $shell '' @('-Version', '0.3.51', '-Unsigned') -setup { $env:AGORA_TEST_NO_KEYGEN = '1' }
        Expect '-Unsigned, a program that says its version installs' ok 'Agora 0.3.51'
        Publish 0.3.51 0.3.40
        Install-Case $shell '' @('-Version', '0.3.51', '-Unsigned') -setup { $env:AGORA_TEST_NO_KEYGEN = '1' }
        Expect '-Unsigned, a program that says another version is refused' refused none

        # F2462: a relative -Dir is the folder under the location the installer runs in, and goes on PATH as a full path, so `agora`
        # from another folder is that program, not one in a `bin` of the other folder.
        Publish 0.3.51 0.3.51
        foreach ($rel in 'bin', '.\bin') {
            Install-Case $shell '' @('-Version', '0.3.51', '-Dir', $rel) -noDir -setup {
                param($r)
                New-Item -ItemType Directory -Force -Path "$T\bin" | Out-Null
                Copy-Item -LiteralPath (Get-Program 'planted') -Destination "$T\bin\agora.exe" -Force
            }
            Expect "a relative -Dir $rel installs under the folder it runs in" ok 'Agora 0.3.51' (Join-Path $script:run 'cwd\bin\agora.exe')
            Expect-Line "a relative -Dir $rel goes on PATH as a full path" 'PATH0=' (Join-Path $script:run 'cwd\bin')
            Expect-Line "a relative -Dir $rel is what runs from another folder" 'WHERE=' (Join-Path $script:run 'cwd\bin\agora.exe')
        }
        Install-Case $shell '' @('-Version', '0.3.51') -noDir -setup { $env:AGORA_INSTALL_DIR = 'bin' }
        Expect 'AGORA_INSTALL_DIR=bin installs under the folder it runs in' ok 'Agora 0.3.51' (Join-Path $script:run 'cwd\bin\agora.exe')
        Expect-Line 'AGORA_INSTALL_DIR=bin goes on PATH as a full path' 'PATH0=' (Join-Path $script:run 'cwd\bin')

        # F2463: a copy on PATH counts as this user's only inside the profile folder, not in one whose name only starts the same.
        Install-Case $shell '' @('-Version', '0.3.51') -noDir -setup {
            param($r)
            New-Item -ItemType Directory -Force -Path "$r\profile2\bin" | Out-Null
            Copy-Item -LiteralPath (Get-Program '0.3.40') -Destination "$r\profile2\bin\agora.exe"
            $env:Path = "$r\profile2\bin;$env:Path"
        }
        Expect "a copy in a folder named like the profile's is left alone" ok 'Agora 0.3.40' (Join-Path $script:run 'profile2\bin\agora.exe')
        Expect 'the program goes to %LOCALAPPDATA%\Programs\agora instead' ok 'Agora 0.3.51' (Join-Path $script:run 'local\Programs\agora\agora.exe')
        Install-Case $shell '' @('-Version', '0.3.51') -noDir -setup {
            param($r)
            New-Item -ItemType Directory -Force -Path "$r\profile\bin" | Out-Null
            Copy-Item -LiteralPath (Get-Program '0.3.40') -Destination "$r\profile\bin\agora.exe"
            $env:Path = "$r\profile\bin;$env:Path"
        }
        Expect 'a copy on PATH inside the profile is replaced where it is' ok 'Agora 0.3.51' (Join-Path $script:run 'profile\bin\agora.exe')

        # ADR-0048 Amendment G: -Desktop installs the release's desktop app for this user once its setup is checked (checksum,
        # signature, and that it says it is the version), and leaves a running app alone.
        Publish 0.3.62 0.3.62
        Publish-Desktop 0.3.62 0.3.62
        # t-9932: a file cannot be the install folder or the parent of one.
        $blocked = Join-Path $T 'blocked'
        foreach ($bad in @($blocked, "$blocked\bin")) {
            Install-Case $shell '' @('-Version', '0.3.62', '-Dir', $bad) -noDir -setup { Set-Content -LiteralPath $blocked -Value 'keep' }
            Expect 'an unusable -Dir refuses the install' refused none
            Expect-Text 'an unusable -Dir suggests another folder' 'pass -Dir'
            Expect-Text 'an unusable -Dir explains the result' 'nothing was installed'
        }
        $setupFile = Join-Path $hostDir 'v0.3.62\agora-desktop-windows-x64.setup.exe'
        Remove-Item -LiteralPath "$setupFile.sha256"
        Install-Case $shell '' @('-Version', '0.3.62') -setup { $env:AGORA_DESKTOP = $null }
        Expect 'without a desktop checksum the default still installs the program' ok 'Agora 0.3.62'
        Expect-App 'without a desktop checksum no setup runs' $app 'none'
        Expect-Text 'the missing desktop download is explained' 'the release has no desktop app to download yet'
        Install-Case $shell '' @('-Version', '0.3.62', '-Desktop')
        Expect 'explicit -Desktop requires the checksum' refused none
        Set-Content -LiteralPath "$setupFile.sha256.offline" -Value 'offline'
        Install-Case $shell '' @('-Version', '0.3.62') -setup { $env:AGORA_DESKTOP = $null }
        Expect 'a network failure downloading the checksum refuses the install' refused none
        Remove-Item -LiteralPath "$setupFile.sha256.offline"
        Publish-Desktop 0.3.62 0.3.62
        Remove-Item -LiteralPath $setupFile
        Install-Case $shell '' @('-Version', '0.3.62') -setup { $env:AGORA_DESKTOP = $null }
        Expect 'a published checksum requires the setup even by default' refused none
        Publish-Desktop 0.3.62 0.3.62
        Install-Case $shell '' @('-Version', '0.3.62', '-Desktop')
        Expect '-Desktop installs the program' ok 'Agora 0.3.62'
        Expect-App '-Desktop installs the desktop app, which says the version' $app '0.3.62'
        Install-Case $shell '' @('-Version', '0.3.62') -setup { $env:AGORA_DESKTOP = '1' }
        Expect-App 'AGORA_DESKTOP=1 is -Desktop' $app '0.3.62'
        Install-Case $shell '' @('-Version', '0.3.62')
        Expect-App 'AGORA_DESKTOP=0 leaves the desktop app out' $app 'none'
        Install-Case $shell '' @('-Version', '0.3.62', '-NoDesktop') -setup { $env:AGORA_DESKTOP = $null }
        Expect '-NoDesktop installs the program' ok 'Agora 0.3.62'
        Expect-App '-NoDesktop leaves the desktop app out' $app 'none'
        Install-Case $shell '' @('-Version', '0.3.62', '-Desktop')
        Expect-App '-Desktop beats AGORA_DESKTOP=0' $app '0.3.62'
        Install-Case $shell '' @('-Version', '0.3.62', '-Desktop', '-NoDesktop')
        Expect '-Desktop and -NoDesktop together are refused' refused none
        Expect-Text '-Desktop and -NoDesktop together say to choose one' 'choose one'
        # t-8934: by default the desktop app is installed where the release has one.
        Install-Case $shell '' @('-Version', '0.3.62') -setup { $env:AGORA_DESKTOP = $null }
        Expect 'by default the program is installed' ok 'Agora 0.3.62'
        Expect-App 'by default the desktop app is installed too, which says the version' $app '0.3.62'
        Install-Case $shell '' @('-Version', '0.3.51') -setup { $env:AGORA_DESKTOP = $null }
        Expect 'by default a release before 0.3.61 installs the program alone' ok 'Agora 0.3.51'
        Expect-App 'by default a release before 0.3.61 has no desktop app' $app 'none'
        Expect-Text 'by default a release before 0.3.61 says why' 'has no desktop app installers'
        Install-Case $shell '' @('-Version', '0.3.62') -setup { $env:AGORA_DESKTOP = $null; $env:AGORA_TEST_APP_RUNNING = '1' }
        Expect 'by default with the app running, the program is still installed' ok 'Agora 0.3.62'
        Expect-App 'by default with the app running, it is left as it is' $app 'none'
        Expect-Text 'with the app running, the rerun line names the version' `
            '& ([scriptblock]::Create((irm https://raw.githubusercontent.com/agora-test/fake/main/install.ps1))) -Version 0.3.62'
        Publish-Desktop 0.3.62 0.3.60
        Install-Case $shell '' @('-Version', '0.3.62', '-Desktop')
        Expect 'a setup that says another version is refused, before anything changes' refused none
        Expect-App 'a setup that says another version is not run' $app 'none'
        Publish-Desktop 0.3.62 0.3.62 ('2' * 64)
        Install-Case $shell '' @('-Version', '0.3.62', '-Desktop')
        Expect 'a setup whose checksum does not match is refused' refused none
        Install-Case $shell '' @('-Version', '0.3.62') -setup { $env:AGORA_DESKTOP = $null }
        Expect 'by default too, a setup whose checksum does not match is refused, nothing installed' refused none
        Expect-App 'by default too, a setup whose checksum does not match is not run' $app 'none'
        Publish-Desktop 0.3.62 0.3.62 '' 'other'
        Install-Case $shell '' @('-Version', '0.3.62', '-Desktop')
        Expect 'a setup signed with another key is refused' refused none
        Expect-App 'a setup signed with another key is not run' $app 'none'
        Install-Case $shell '' @('-Version', '0.3.51', '-Desktop')
        Expect '-Desktop for a release before 0.3.61 is refused' refused none

        # ADR-0019 Amendment B: from 0.3.63 the setup must also be the one the release's signed desktop manifest names (its size and
        # SHA-256, for this version, signed under its own namespace). Each refusal changes nothing: neither the program nor the app.
        if (-not $node) { Write-Host "skip [$shell] the desktop manifest cases (no node to write the manifest)"; continue }
        Publish 0.3.63 0.3.63
        Publish-Desktop 0.3.63 0.3.63
        Publish-DesktopManifest 0.3.63
        Install-Case $shell '' @('-Version', '0.3.63', '-Desktop')
        Expect 'from 0.3.63, a setup the signed desktop manifest names installs' ok 'Agora 0.3.63'
        Expect-App 'from 0.3.63, the app it names is installed' $app '0.3.63'
        Expect-Text 'from 0.3.63, the desktop manifest is said to be verified' 'Desktop app: checksum, release signature and desktop manifest verified'
        $named = Join-Path $hostDir 'v0.3.63\agora-desktop-manifest.json'
        $kept = [IO.File]::ReadAllBytes($named); $keptSig = [IO.File]::ReadAllBytes("$named.sig")
        foreach ($other in @(@('0.3.62', 'an older signed setup'), @('0.3.63-other', 'another signed setup that says 0.3.63'))) {
            if ($other[0] -eq '0.3.63-other') {
                Copy-Item -LiteralPath (Build-Exe 'setup-0.3.63-other' ((Get-Content -Raw -LiteralPath (Join-Path $T 'setup-0.3.63.cs')) + "`n// another build`n")) `
                    -Destination (Join-Path $hostDir 'v0.3.63\agora-desktop-windows-x64.setup.exe') -Force
                $f = Join-Path $hostDir 'v0.3.63\agora-desktop-windows-x64.setup.exe'
                [IO.File]::WriteAllText("$f.sha256", "$(Get-Sha $f)  agora-desktop-windows-x64.setup.exe`n", $utf8)
                Sign $f 'file'
            }
            else { Publish-Desktop 0.3.63 $other[0] }
            [IO.File]::WriteAllBytes($named, $kept); [IO.File]::WriteAllBytes("$named.sig", $keptSig)
            Install-Case $shell '' @('-Version', '0.3.63', '-Desktop')
            Expect "from 0.3.63, $($other[1]) under the tag, not the manifest's, is refused" refused none
            Expect-App "from 0.3.63, $($other[1]) is not run" $app 'none'
        }
        Publish-Desktop 0.3.63 0.3.63
        Remove-Item -LiteralPath $named, "$named.sig"
        Install-Case $shell '' @('-Version', '0.3.63', '-Desktop')
        Expect 'from 0.3.63, a release with no desktop manifest is refused' refused none
        Publish-DesktopManifest 0.3.63 -tag 'v0.3.64'
        Install-Case $shell '' @('-Version', '0.3.63', '-Desktop')
        Expect 'from 0.3.63, a desktop manifest of another version is refused' refused none
        Publish-DesktopManifest 0.3.63 -append
        Install-Case $shell '' @('-Version', '0.3.63', '-Desktop')
        Expect 'from 0.3.63, a desktop manifest changed after it was signed is refused' refused none
        Publish-DesktopManifest 0.3.63 -namespace 'file'
        Install-Case $shell '' @('-Version', '0.3.63', '-Desktop')
        Expect 'from 0.3.63, a desktop manifest signed under another namespace is refused' refused none
        Expect-App 'from 0.3.63, no refused case ran a setup' $app 'none'
    }
}
finally {
    if ($tlsHost) { Stop-Process -Id $tlsHost.Id -Force -ErrorAction SilentlyContinue; $tlsHost.WaitForExit(5000) | Out-Null }
    Pop-Location
    Remove-Item -LiteralPath $T -Recurse -Force -ErrorAction SilentlyContinue
}

if ($failures -gt 0) {
    Write-Host "test-install: $failures failed"
    exit 1
}
Write-Host 'test-install: all passed'
# The script's own result: run dot-sourced (as GitHub Actions' pwsh step runs a file), the step would otherwise end with the exit code of
# the last program it started, such as a refused install's shell.
exit 0
