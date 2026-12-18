$ErrorActionPreference = 'Stop'

$Repo = if ($env:PAKURU_REPO) { $env:PAKURU_REPO } else { 'nguyen-nbtk05/pakuru' }
$Version = if ($env:PAKURU_VERSION) { $env:PAKURU_VERSION } else { 'latest' }
$InstallDir = if ($env:PAKURU_INSTALL_DIR) {
    $env:PAKURU_INSTALL_DIR
} else {
    Join-Path $env:USERPROFILE '.local\bin'
}

[Net.ServicePointManager]::SecurityProtocol =
    [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$archRaw = $null
try {
    $archRaw = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
} catch {
    $archRaw = $env:PROCESSOR_ARCHITECTURE
}

switch ($archRaw.ToUpperInvariant()) {
    'X64' { $archTriple = 'x86_64' }
    'AMD64' { $archTriple = 'x86_64' }
    'ARM64' { $archTriple = 'aarch64' }
    default {
        throw "Pakuru installer: unsupported Windows architecture '$archRaw'."
    }
}

$target = "$archTriple-pc-windows-msvc"

if ($Version -eq 'latest') {
    $tag = $null
    try {
        $req = [System.Net.WebRequest]::Create("https://github.com/$Repo/releases/latest")
        if ($req -is [System.Net.HttpWebRequest]) {
            $req.AllowAutoRedirect = $true
            $req.UserAgent = 'pakuru-installer'
        }
        $resp = $req.GetResponse()
        try {
            $finalUri = $resp.ResponseUri.AbsoluteUri
            if ($finalUri -match '/releases/tag/([^/?#]+)$') {
                $tag = $Matches[1]
            }
        } finally {
            $resp.Close()
        }
    } catch {
        $tag = $null
    }

    if (-not $tag) {
        $release = Invoke-RestMethod `
            -Uri "https://api.github.com/repos/$Repo/releases/latest" `
            -Headers @{ 'User-Agent' = 'pakuru-installer' }
        $tag = $release.tag_name
    }

    if (-not $tag) {
        throw "Pakuru installer: could not determine latest release tag from $Repo."
    }
} else {
    $tag = $Version
}

$archive = "pakuru-$tag-$target.zip"
$baseUrl = "https://github.com/$Repo/releases/download/$tag"

$tmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("pakuru-install-" + [System.Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null

try {
    $archivePath = Join-Path $tmpDir $archive
    $checksumsPath = Join-Path $tmpDir 'checksums.sha256'
    $extractDir = Join-Path $tmpDir 'extract'

    Write-Host "Installing pakuru $tag ($target)..."
    Invoke-WebRequest -UseBasicParsing -Uri "$baseUrl/$archive" -OutFile $archivePath

    try {
        Invoke-WebRequest -UseBasicParsing -Uri "$baseUrl/checksums.sha256" -OutFile $checksumsPath
        $expected = $null
        foreach ($line in (Get-Content -Path $checksumsPath)) {
            if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?\.?/?(.+?)\s*$') {
                $name = $Matches[2].Trim()
                if ($name -eq $archive) {
                    $expected = $Matches[1].ToLowerInvariant()
                    break
                }
            }
        }
        if ($expected) {
            $actual = (Get-FileHash -Path $archivePath -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($actual -ne $expected) {
                throw "Pakuru installer: SHA-256 checksum mismatch for $archive."
            }
        }
    } catch {
        if ($_.Exception.Message -like '*SHA-256 checksum mismatch*') {
            throw
        }
    }

    Expand-Archive -Path $archivePath -DestinationPath $extractDir -Force
    $downloadedExe = Join-Path $extractDir 'pakuru.exe'
    if (-not (Test-Path -LiteralPath $downloadedExe)) {
        throw "Pakuru installer: 'pakuru.exe' was not found inside $archive."
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $destExe = Join-Path $InstallDir 'pakuru.exe'
    $backupExe = "$destExe.old"

    Remove-Item -LiteralPath $backupExe -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $destExe) {
        try {
            Move-Item -LiteralPath $destExe -Destination $backupExe -Force
        } catch {
            # If pakuru.exe cannot be moved aside, Copy-Item will report cleanly below.
        }
    }

    try {
        Copy-Item -LiteralPath $downloadedExe -Destination $destExe -Force
    } catch {
        if ((Test-Path -LiteralPath $backupExe) -and -not (Test-Path -LiteralPath $destExe)) {
            Move-Item -LiteralPath $backupExe -Destination $destExe -Force -ErrorAction SilentlyContinue
        }
        throw
    }
    Remove-Item -LiteralPath $backupExe -Force -ErrorAction SilentlyContinue

    Write-Host "Installed pakuru to $destExe"

    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    $pathEntries = @()
    if ($userPath) {
        $pathEntries = $userPath -split ';' | Where-Object { $_ -ne '' }
    }
    $normalizedTarget = $InstallDir.TrimEnd('\')
    $inUserPath = $pathEntries | Where-Object { $_.TrimEnd('\') -ieq $normalizedTarget }
    if (-not $inUserPath) {
        $newUserPath = if ($userPath -and -not $userPath.EndsWith(';')) {
            "$userPath;$InstallDir"
        } else {
            "$userPath$InstallDir"
        }
        [Environment]::SetEnvironmentVariable('Path', $newUserPath, 'User')
        Write-Host "Added $InstallDir to user PATH."
    }

    $inSessionPath = ($env:Path -split ';') | Where-Object {
        $_ -ne '' -and $_.TrimEnd('\') -ieq $normalizedTarget
    }
    if (-not $inSessionPath) {
        $env:Path = "$InstallDir;$env:Path"
    }
} finally {
    Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
}
