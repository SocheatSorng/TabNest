# One-command build: checks, tests, audit, then a release exe in dist\.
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
