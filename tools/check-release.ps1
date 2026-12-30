# Refuses a version tag that doesn't fit the code, and writes the release notes. The release workflow runs this
# first. It changes nothing else.
param(
    [Parameter(Mandatory = $true)][string]$Tag,
    [Parameter(Mandatory = $true)][string]$Notes
)
$ErrorActionPreference = 'Stop'
# Not as a default above: Windows PowerShell doesn't know its own place there yet.
$Folder = Split-Path $PSScriptRoot

function Deny-Release($why) {
    Write-Host "Refused: $why"
    exit 1
}

$number = '(0|[1-9][0-9]*)'
if ($Tag -cnotmatch "^v$number\.$number\.$number\z") { Deny-Release 'a version tag looks like v1.2.3.' }
$version = $Tag.Substring(1)

$manifest = [IO.File]::ReadAllText((Join-Path $Folder 'Cargo.toml'))
$inCode = [regex]::Match($manifest, '(?m)^version = "([^"]+)"').Groups[1].Value
if ($inCode -cne $version) { Deny-Release "the tag says $version, but Cargo.toml says $inCode." }

git -C $Folder merge-base --is-ancestor HEAD refs/remotes/origin/main
if ($LASTEXITCODE -ne 0) { Deny-Release 'this commit is not on main.' }

$changelog = [IO.File]::ReadAllText((Join-Path $Folder 'CHANGELOG.md'))
$heading = '(?ms)^## ' + [regex]::Escape($version) + '( [^\r\n]*)?\r?\n(?<text>.*?)(?=^## |\z)'
$changes = [regex]::Match($changelog, $heading).Groups['text'].Value.Trim()
if (-not $changes) { Deny-Release "CHANGELOG.md says nothing about $version." }

$text = @"
$changes

## Before you install

- For Windows 10 22H2 only, 64-bit.
- The installer isn't signed, so Windows may warn about it.
- GitHub built it from this version's source code. ``SHA256SUMS.txt`` holds its checksum. In PowerShell,
  ``Get-FileHash .\TabNest-$version-setup.exe`` must show the same one.
"@
[IO.File]::WriteAllText($Notes, $text.Replace("`r`n", "`n") + "`n")
Write-Host "$Tag fits."
