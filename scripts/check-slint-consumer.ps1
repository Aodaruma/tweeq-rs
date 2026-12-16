param(
    [string]$Toolchain = '1.92.0',
    [switch]$Offline,
    [switch]$RunNative,
    [switch]$LatestSlint
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$output = Join-Path $repo "target/slint-consumer/$PID"
$packages = Join-Path $output 'packages'
$packageTarget = Join-Path $output 'packaging'
$target = Join-Path $output 'target'
if ($env:CARGO_TARGET_DIR) {
    $target = [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR, $repo)
}
$offlineArgument = @()
if ($Offline) {
    $offlineArgument += '--offline'
}

Push-Location $repo
try {
    cargo "+$Toolchain" package -p tweeq-slint -p tweeq-slint-editor --target-dir $packageTarget --no-verify --allow-dirty --locked @offlineArgument
    New-Item -ItemType Directory -Path $packages -Force | Out-Null
    Copy-Item -Path (Join-Path $repo 'tests/slint-consumer/*') -Destination $output -Recurse
    Copy-Item -LiteralPath (Join-Path $repo 'crates/tweeq-slint-demo/ui/app-shell-view.slint'), (Join-Path $repo 'crates/tweeq-slint-demo/src/shell_camera.rs') -Destination $output
    foreach ($name in @('tweeq-slint', 'tweeq-slint-editor')) {
        tar -xf (Join-Path $packageTarget "package/$name-0.2.0-alpha.2.crate") -C $packages
    }
    $manifest = Join-Path $output 'Cargo.toml'
    $lockArgument = @()
    if ($LatestSlint) {
        # Use the active compiler's Rust version and allow compatible Slint releases above the fixture's pins.
        $contents = Get-Content -LiteralPath $manifest -Raw
        $contents = $contents -replace '(?m)^rust-version = "[^"]*"\r?\n', ''
        # Keep the packaged crates outside the workspace so their MSRV does not cap resolution.
        $excluded = (Get-ChildItem -LiteralPath $packages -Directory | ForEach-Object { '"packages/{0}"' -f $_.Name }) -join ', '
        $contents = $contents -replace '(?m)^\[workspace\](\r?\n)', ('[workspace]$1exclude = [{0}]$1' -f $excluded)
        $contents = $contents -replace '(?m)^((?:slint|slint-build|i-slint-backend-winit) = (?:\{ version = )?")=', '$1'
        Set-Content -LiteralPath $manifest -Value $contents -NoNewline
        $fixture = cargo "+$Toolchain" metadata --no-deps --format-version 1 --manifest-path $manifest @offlineArgument | ConvertFrom-Json
        if ($fixture.workspace_members.Count -ne 1 -or $fixture.packages[0].rust_version) {
            throw 'Expected only the consumer in the workspace, with no fixed Rust version.'
        }
        cargo "+$Toolchain" generate-lockfile --manifest-path $manifest @offlineArgument
        $lockArgument = @('--locked')
        $versions = @(cargo "+$Toolchain" tree --manifest-path $manifest --target wasm32-unknown-unknown --depth 1 --prefix none @lockArgument @offlineArgument |
            Select-String '^(?:slint|slint-build|i-slint-backend-winit) v(\S+)' |
            ForEach-Object { $_.Matches[0].Groups[1].Value })
        if ($versions.Count -ne 3 -or @($versions | Sort-Object -Unique).Count -ne 1) {
            throw "Expected matching Slint runtime, compiler and Winit backend versions; got $($versions -join ', ')."
        }
        Write-Host "Checking Slint $($versions[0]) on Rust $Toolchain."
    } else {
        Copy-Item -LiteralPath (Join-Path $repo 'Cargo.lock') -Destination $output
    }
    cargo "+$Toolchain" check --manifest-path $manifest --target-dir $target @lockArgument @offlineArgument
    cargo "+$Toolchain" check --manifest-path $manifest --target-dir $target --target wasm32-unknown-unknown @lockArgument @offlineArgument
    if ($RunNative) {
        cargo "+$Toolchain" run --manifest-path $manifest --target-dir $target --bin tweeq-slint-consumer @lockArgument @offlineArgument -- --smoke
    }
} finally {
    Pop-Location
}
