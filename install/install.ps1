# Installs triple-m for your user only (no admin). Run it from the folder you unpacked.
# It copies triple-m.exe to %LOCALAPPDATA%\triple-m\bin and adds that folder to YOUR PATH.
# Read it first: it is short.
param([switch]$NoPath)
$ErrorActionPreference = 'Stop'

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$exe = Join-Path $here 'triple-m.exe'
if (-not (Test-Path $exe)) {
    Write-Error "triple-m.exe was not found next to this script ($here). Unpack the whole download first."
    exit 1
}

$dest = Join-Path $env:LOCALAPPDATA 'triple-m\bin'
New-Item -ItemType Directory -Force -Path $dest | Out-Null
Copy-Item -Force $exe (Join-Path $dest 'triple-m.exe')
Write-Host "Installed: $dest\triple-m.exe"

if (-not $NoPath) {
    $current = [Environment]::GetEnvironmentVariable('Path', 'User')
    if ($null -eq $current) { $current = '' }
    $parts = $current -split ';' | Where-Object { $_ -ne '' }
    if ($parts -notcontains $dest) {
        $new = (($parts + $dest) -join ';')
        [Environment]::SetEnvironmentVariable('Path', $new, 'User')
        Write-Host "Added $dest to your PATH."
    }
}
Write-Host ''
Write-Host 'Open a NEW Command Prompt window, then run:'
Write-Host '  triple-m setup    (asks for your free Groq key once)'
Write-Host '  triple-m doctor   (checks everything)'
