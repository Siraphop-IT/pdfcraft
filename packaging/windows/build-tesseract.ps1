<#
.SYNOPSIS
  Build the static tesseract.exe that BMU PDF's Windows packages ship for Thai OCR.

.DESCRIPTION
  Builds Tesseract 5 with vcpkg, pinned to one vcpkg commit, as a single static executable (the
  C runtime and every library linked in; it imports only Windows system DLLs), and writes it with
  the licence of each library in it to -Out:

    tesseract.exe
    licenses\<package>.txt    one per library linked in (vcpkg's copyright files)
    NOTICE.txt                what is in it, and where its source is

  Only Tesseract's and Leptonica's core features are asked for, and every package vcpkg installs
  for the target must be on the allow-list below (permissive licences only: Apache-2.0, BSD, MIT,
  0BSD, zlib, libpng, libtiff, IJG). The UB Mannheim installer is not used: its DLLs include
  jbigkit (GPL-2.0) and libiconv (LGPL), which BMU PDF does not redistribute.

  The language data is not here: Tesseract's Thai model ships in models\ (ATTRIBUTION.toml,
  `cargo xtask models`), where the app tells Tesseract to read it.

  Needs: git, the MSVC build tools (and, for -Arch arm64, the ARM64 ones) and the network. vcpkg
  fetches CMake and Ninja itself. Its metrics are switched off.

.EXAMPLE
  pwsh packaging/windows/build-tesseract.ps1 -Arch x64 -Out target\tesseract-x64
#>
param(
  [ValidateSet('x64', 'x86', 'arm64')] [string] $Arch = 'x64',
  [Parameter(Mandatory)] [string] $Out,
  # Where vcpkg is cloned (reused between runs; its binary cache makes a rebuild quick).
  [string] $VcpkgRoot = $(if ($env:BMU_VCPKG_ROOT) { $env:BMU_VCPKG_ROOT } else { Join-Path $env:LOCALAPPDATA 'bmu-build\vcpkg' })
)
$ErrorActionPreference = 'Stop'

# vcpkg at this commit builds tesseract 5.5.4 and leptonica 1.87.0.
$VcpkgCommit = 'e6d62cc9ce8f8d9687df14521118f2ec3c10ee6a'
$Triplet = "$Arch-windows-static"
# Every package linked into tesseract.exe, and only these; with each one's licence.
$Allowed = [ordered]@{
  'tesseract'     = 'Apache-2.0'
  'leptonica'     = 'BSD-2-Clause (Leptonica licence)'
  'giflib'        = 'MIT'
  'libjpeg-turbo' = 'IJG AND BSD-3-Clause AND Zlib'
  'liblzma'       = '0BSD'
  'libpng'        = 'libpng-2.0'
  'libwebp'       = 'BSD-3-Clause'
  'openjpeg'      = 'BSD-2-Clause'
  'tiff'          = 'libtiff'
  'zlib'          = 'Zlib'
}

function Invoke-Native([string] $What, [scriptblock] $Block) {
  Write-Output "==> $What"
  & $Block
  if ($LASTEXITCODE -ne 0) { throw "$What failed with exit code $LASTEXITCODE" }
}

$env:VCPKG_DISABLE_METRICS = '1'
if (-not (Test-Path (Join-Path $VcpkgRoot '.git'))) {
  New-Item -ItemType Directory -Force -Path (Split-Path $VcpkgRoot) | Out-Null
  Invoke-Native 'git clone vcpkg' { git clone --quiet https://github.com/microsoft/vcpkg.git $VcpkgRoot }
}
Invoke-Native "vcpkg at $VcpkgCommit" {
  git -C $VcpkgRoot fetch --quiet origin $VcpkgCommit
  if ($LASTEXITCODE -eq 0) { git -C $VcpkgRoot -c advice.detachedHead=false checkout --quiet $VcpkgCommit }
}
$Vcpkg = Join-Path $VcpkgRoot 'vcpkg.exe'
Invoke-Native 'bootstrap vcpkg' { & (Join-Path $VcpkgRoot 'bootstrap-vcpkg.bat') -disableMetrics }
Invoke-Native "vcpkg install tesseract ($Triplet)" {
  & $Vcpkg install "leptonica[core]:$Triplet" "tesseract[core]:$Triplet" --clean-after-build
}

# Nothing but the allow-list may be linked in: a new dependency needs its licence read first.
$Linked = @(& $Vcpkg list | ForEach-Object { ($_ -split '\s+')[0] } | Where-Object { $_ -like "*:$Triplet" } |
    ForEach-Object { ($_ -split '[:\[]')[0] } | Sort-Object -Unique)
# Fail closed: a list that can't be read must not pass as "nothing unexpected".
if ($Linked -notcontains 'tesseract' -or $Linked -notcontains 'leptonica') { throw "could not read vcpkg's package list for $Triplet" }
$unexpected = @($Linked | Where-Object { -not $Allowed.Contains($_) })
if ($unexpected) { throw "vcpkg linked packages that are not on the allow-list: $($unexpected -join ', ')" }

$Tree = Join-Path $VcpkgRoot "installed\$Triplet"
$Exe = Join-Path $Tree 'tools\tesseract\tesseract.exe'
if (-not (Test-Path $Exe)) { throw "vcpkg built no $Exe" }

Remove-Item -Recurse -Force $Out -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path (Join-Path $Out 'licenses') | Out-Null
Copy-Item $Exe $Out

# The PE header's machine must match -Arch.
$bytes = [System.IO.File]::ReadAllBytes((Join-Path $Out 'tesseract.exe'))
$pe = [BitConverter]::ToInt32($bytes, 0x3C)
$machine = [BitConverter]::ToUInt16($bytes, $pe + 4)
$want = switch ($Arch) { 'x64' { 0x8664 } 'x86' { 0x14C } 'arm64' { 0xAA64 } }
if ($machine -ne $want) { throw "tesseract.exe is for machine 0x$('{0:X}' -f $machine), expected 0x$('{0:X}' -f $want)" }

$notice = @(
  'Tesseract OCR for BMU PDF (Thai text recognition)'
  ''
  "tesseract.exe is Tesseract built with vcpkg (https://github.com/microsoft/vcpkg, commit $VcpkgCommit),"
  "triplet $Triplet, by packaging/windows/build-tesseract.ps1. It links these libraries statically;"
  "each one's licence is in licenses\<name>.txt, and its source is named by the vcpkg port"
  "(https://github.com/microsoft/vcpkg/tree/$VcpkgCommit/ports/<name>)."
  ''
)
foreach ($p in $Linked) {
  $copyright = Join-Path $Tree "share\$p\copyright"
  if (-not (Test-Path $copyright)) { throw "no licence for $p ($copyright)" }
  Copy-Item $copyright (Join-Path $Out "licenses\$p.txt")
  $spdx = Join-Path $Tree "share\$p\vcpkg.spdx.json"
  $version = if (Test-Path $spdx) {
    (Get-Content $spdx -Raw | ConvertFrom-Json).packages | Where-Object { $_.name -eq $p } | Select-Object -First 1 -ExpandProperty versionInfo
  }
  $notice += ('  {0,-14} {1,-12} {2}' -f $p, $version, $Allowed[$p])
}
$notice | Set-Content -Encoding utf8 (Join-Path $Out 'NOTICE.txt')
Get-ChildItem -Recurse $Out | Format-Table FullName, Length
