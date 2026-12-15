# Installs bla — Blablador on the command line — on Windows. Downloads the build from the latest release, checks it
# against SHA256SUMS.txt and puts bla.exe in %LOCALAPPDATA%\Programs\bla, which it adds to your PATH.
#
#   powershell -ExecutionPolicy ByPass -c "iex ((New-Object Net.WebClient).DownloadString('https://surak.github.io/blablador-ios/install.ps1'))"
#
# It runs through iex, where a param() block does nothing: BLA_DIR, BLA_VERSION and BLA_DRY_RUN=1 choose instead.


# The whole installer is one function, called on the last line: a download that stops halfway defines a partial
# function and never reaches the call, so nothing runs from a cut-off script.
function Invoke-Install {
$Dir = if ($env:BLA_DIR) { $env:BLA_DIR } else { "$env:LOCALAPPDATA\Programs\bla" }
$Version = "$env:BLA_VERSION"
$DryRun = $env:BLA_DRY_RUN -eq '1'

$ErrorActionPreference = 'Stop'
$repo = 'surak/blablador-ios'

function Say($text) { Write-Host $text }

function Get-Hash($file) {
    # Get-FileHash only exists from PowerShell 4 on (Windows 8.1); older systems hash by hand.
    if (Get-Command Get-FileHash -ErrorAction SilentlyContinue) {
        return (Get-FileHash -Algorithm SHA256 -Path $file).Hash.ToLower()
    }
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($sha.ComputeHash([IO.File]::ReadAllBytes($file))).Replace('-', '').ToLower() }
    finally { $sha.Dispose() }
}

# ---------- Which build this machine needs ----------

# The machine's own architecture: PROCESSOR_ARCHITECTURE says AMD64 inside an emulated x64 PowerShell on an ARM PC.
$osArch = try { [string][System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture } catch { $env:PROCESSOR_ARCHITECTURE }
$platform = switch -regex ($osArch) {
    '^(Arm64|ARM64)$' { 'windows-arm64' }
    '^(X64|AMD64)$' { 'windows-x86_64' }
    default { throw "no build for $osArch Windows; 64-bit x86 and ARM64 are built. See https://github.com/$repo/releases/latest" }
}

# ---------- Downloading ----------

[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

if (-not $Version) {
    try { $Version = (Invoke-RestMethod "https://api.github.com/repos/$repo/releases/latest" -UseBasicParsing).tag_name }
    catch { throw 'could not ask GitHub for the latest version; set BLA_VERSION=v3.12.2 and try again' }
}

$number = $Version -replace '^v', ''
$name = "Blablador-$number-bla-$platform.zip"
$base = "https://github.com/$repo/releases/download/$Version"

Say "bla $number for $platform -> $Dir\bla.exe"
if ($DryRun) {
    Say "would download $base/$name and $base/SHA256SUMS.txt"
    return
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("bla-install-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp -Force | Out-Null
try {
    $file = Join-Path $tmp $name
    try {
        Invoke-RestMethod -Uri "$base/$name" -OutFile $file -UseBasicParsing
        Invoke-RestMethod -Uri "$base/SHA256SUMS.txt" -OutFile "$tmp\SHA256SUMS.txt" -UseBasicParsing
    } catch {
        throw "could not download $base/$name : $($_.Exception.Message)"
    }

    $line = Select-String -Path "$tmp\SHA256SUMS.txt" -Pattern ("^([0-9a-f]{64})  " + [regex]::Escape($name) + '$') |
        Select-Object -First 1
    if (-not $line) { throw "$name is not in SHA256SUMS.txt" }
    $want = $line.Matches[0].Groups[1].Value
    $got = Get-Hash $file
    if ($got -ne $want) { throw "the download does not match SHA256SUMS.txt ($got, expected $want)" }

    Expand-Archive -Path $file -DestinationPath $tmp -Force
    $exe = Get-ChildItem -Path $tmp -Recurse -Filter bla.exe -File | Select-Object -First 1
    if (-not $exe) { throw 'the archive has no bla.exe in it' }

    # ---------- Installing ----------

    New-Item -ItemType Directory -Path $Dir -Force | Out-Null
    # bla cannot be replaced while it runs, so the new one goes in beside it and takes its place by a rename.
    $new = Join-Path $Dir 'bla.new.exe'
    Copy-Item $exe.FullName $new -Force
    try {
        Move-Item -Path $new -Destination (Join-Path $Dir 'bla.exe') -Force
    } catch {
        Remove-Item $new -Force -ErrorAction SilentlyContinue
        throw "cannot write $Dir\bla.exe; is bla running? Close it and try again"
    }
    # The README of this version, next to the program.
    $readme = Get-ChildItem -Path $tmp -Recurse -Filter README.md -File | Select-Object -First 1
    if ($readme) { Copy-Item $readme.FullName (Join-Path $Dir 'README.md') -Force }

    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (-not $userPath) { $userPath = '' }
    $onPath = ($userPath -split ';' | Where-Object { $_ -and $_.TrimEnd('\') -ieq $Dir.TrimEnd('\') }).Count -gt 0
    $inThisShell = ($env:Path -split ';' | Where-Object { $_ -and $_.TrimEnd('\') -ieq $Dir.TrimEnd('\') }).Count -gt 0
    if (-not $onPath) {
        $joined = if ($userPath.TrimEnd(';')) { $userPath.TrimEnd(';') + ';' + $Dir } else { $Dir }
        [Environment]::SetEnvironmentVariable('Path', $joined, 'User')
    }

    Say ''
    Say "Installed $(& (Join-Path $Dir 'bla.exe') --version) as $Dir\bla.exe"
    if (-not $inThisShell) {
        Say ''
        Say 'Open a new terminal so that bla is on your PATH (this one does not see the change).'
    }
    if (-not (Test-Path (Join-Path $env:USERPROFILE '.bla\.apikey')) -and -not $env:BLABLADOR_API_KEY) {
        Say ''
        Say 'Next: bla login   (paste your Blablador API key), then: bla "hello"'
    }
} finally {
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
}

Invoke-Install
