param(
    [ValidateSet("auto", "x64", "arm64")]
    [string]$Arch = "auto"
)

$ErrorActionPreference = "Stop"

if ($Arch -eq "auto") {
    if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") {
        $Arch = "arm64"
    } else {
        $Arch = "x64"
    }
}

$targetTriple = if ($Arch -eq "arm64") { "aarch64-pc-windows-msvc" } else { "x86_64-pc-windows-msvc" }
$vcBase = "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build"
$vcvars = if ($Arch -eq "arm64") {
    if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") {
        Join-Path $vcBase "vcvarsarm64.bat"
    } else {
        Join-Path $vcBase "vcvarsamd64_arm64.bat"
    }
} else {
    Join-Path $vcBase "vcvars64.bat"
}

if (Test-Path $vcvars) {
    cmd /c "`"$vcvars`" >nul && cargo build --release --offline --target $targetTriple"
    $exe = Join-Path $PSScriptRoot "target\$targetTriple\release\boom-studio.exe"
} else {
    cargo build --release --target $targetTriple
    $exe = Join-Path $PSScriptRoot "target\$targetTriple\release\boom-studio.exe"
}

if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

if (Test-Path $exe) {
    $sizeMb = [math]::Round((Get-Item $exe).Length / 1MB, 2)
    Write-Host "Built $exe ($sizeMb MB)"
}
