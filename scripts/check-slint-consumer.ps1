param(
    [string]$Toolchain = '1.92.0',
    [switch]$Offline,
    [switch]$RunNative
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$output = Join-Path $repo "target/slint-consumer/$PID"
$packages = Join-Path $output 'packages'
$packageTarget = Join-Path $repo 'target'
$target = Join-Path $output 'target'
if ($env:CARGO_TARGET_DIR) {
    $packageTarget = [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR, $repo)
    $target = $packageTarget
}
$offlineArgument = @()
if ($Offline) {
    $offlineArgument += '--offline'
}

Push-Location $repo
try {
    cargo "+$Toolchain" package -p tweeq-slint -p tweeq-slint-build --no-verify --allow-dirty --locked @offlineArgument
    New-Item -ItemType Directory -Path $packages -Force | Out-Null
    Copy-Item -Path (Join-Path $repo 'tests/slint-consumer/*') -Destination $output -Recurse
    Copy-Item -LiteralPath (Join-Path $repo 'crates/tweeq-slint-demo/ui/app-shell-view.slint'), (Join-Path $repo 'crates/tweeq-slint-demo/src/shell_camera.rs') -Destination $output
    Copy-Item -LiteralPath (Join-Path $repo 'Cargo.lock') -Destination $output
    foreach ($name in @('tweeq-slint', 'tweeq-slint-build')) {
        tar -xf (Join-Path $packageTarget "package/$name-0.1.0-alpha.2.crate") -C $packages
    }
    $manifest = Join-Path $output 'Cargo.toml'
    cargo "+$Toolchain" check --manifest-path $manifest --target-dir $target @offlineArgument
    cargo "+$Toolchain" check --manifest-path $manifest --target-dir $target --target wasm32-unknown-unknown @offlineArgument
    if ($RunNative) {
        cargo "+$Toolchain" run --manifest-path $manifest --target-dir $target --bin tweeq-slint-consumer @offlineArgument -- --smoke
    }
} finally {
    Pop-Location
}
