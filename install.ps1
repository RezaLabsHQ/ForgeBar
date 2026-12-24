# Installs ForgeBar for the current user on Windows 10 (1803) or newer. No admin rights needed.
#
#   irm https://github.com/RezaLabsHQ/ForgeBar/releases/latest/download/install.ps1 | iex
#
# $env:FORGEBAR_VERSION = 'v1.0.0'   installs that version instead of the latest
# $env:FORGEBAR_FROM = 'C:\folder'   uses release files you already downloaded

function Install-ForgeBar {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $releases = 'https://github.com/RezaLabsHQ/ForgeBar/releases'
    $from = if ($env:FORGEBAR_VERSION) { "$releases/download/$env:FORGEBAR_VERSION" } else { "$releases/latest/download" }
    $setup = 'ForgeBar-windows-x64-setup.exe'
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
    New-Item -ItemType Directory $tmp | Out-Null
    try {
        foreach ($file in 'SHA256SUMS', $setup) {
            if ($env:FORGEBAR_FROM) {
                Copy-Item (Join-Path $env:FORGEBAR_FROM $file) $tmp
            } else {
                Invoke-WebRequest -UseBasicParsing "$from/$file" -OutFile (Join-Path $tmp $file)
            }
        }
        $line = Get-Content (Join-Path $tmp 'SHA256SUMS') | Where-Object { $_ -match "^([0-9a-f]{64}) [ *]$([regex]::Escape($setup))$" }
        $want = if ($line) { ($line -split ' ')[0] }
        $got = (Get-FileHash (Join-Path $tmp $setup) -Algorithm SHA256).Hash
        if (-not $want -or $want -ne $got) { throw "$setup does not match its checksum, so nothing was installed" }

        $run = Start-Process (Join-Path $tmp $setup) -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru
        if ($run.ExitCode -ne 0) { throw "the installer stopped with code $($run.ExitCode)" }
        Write-Host 'ForgeBar is installed. Open it once from the Start menu; after that, press Alt+Space.'
    } finally {
        Remove-Item -Recurse -Force $tmp
    }
}

Install-ForgeBar
