# One-command build: checks, tests, audit, then a release exe and the installer in dist\. It installs nothing.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Invoke-Step($name, [scriptblock]$cmd) {
    Write-Host "==> $name"
    & $cmd
    if ($LASTEXITCODE -ne 0) { throw "$name failed (exit $LASTEXITCODE)" }
}

Invoke-Step 'format check' { cargo fmt --all --check }
Invoke-Step 'clippy' { cargo clippy --workspace --all-targets --all-features --locked -- -D warnings }
Invoke-Step 'tests' { cargo test --workspace --locked }
Invoke-Step 'dependency audit' { cargo deny check }
Invoke-Step 'release build' { cargo build --release --locked }

New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\tabnest.exe, LICENSE dist\ -Force
Write-Host 'Built dist\tabnest.exe'

# Inno Setup 6, installed for this user or for everyone.
$iscc = @("$env:LOCALAPPDATA\Programs", ${env:ProgramFiles(x86)}, $env:ProgramFiles) |
    Where-Object { $_ } | ForEach-Object { Join-Path $_ 'Inno Setup 6\ISCC.exe' } |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 is missing, so there is no installer. The program itself is ready.' }
$version = (Get-Item target\release\tabnest.exe).VersionInfo.FileVersion
Invoke-Step 'installer' { & $iscc /Qp "/DVersion=$version" installer\tabnest.iss }
Write-Host "Built dist\TabNest-$version-setup.exe"
