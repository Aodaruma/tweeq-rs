$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$root = $env:GITHUB_WORKSPACE
$stage = New-Item -ItemType Directory (Join-Path $env:RUNNER_TEMP $env:DEMO_ZIP)
$isSlint = $env:DEMO_BIN -eq 'tweeq-slint-demo'
$exe = "$env:DEMO_BIN.exe"
Copy-Item "target/$env:TARGET/release/$exe" $stage
Copy-Item "$root/LICENSE" $stage
if ($isSlint) {
    Copy-Item "$root/crates/tweeq-slint/NOTICE.md", "$root/crates/tweeq-slint/ui/Geist-OFL.txt" $stage
} else {
    Copy-Item "$root/gpui/tweeq-gpui/NOTICE.md" $stage
}

# Preserve packaged notices for the Windows runtime dependency tree.
$cargoHome = $env:CARGO_HOME ?? (Join-Path $HOME '.cargo')
$licenses = New-Item -ItemType Directory (Join-Path $stage 'third-party')
cargo tree --locked --color never -p $env:DEMO_BIN --target $env:TARGET -e normal,no-proc-macro --prefix none --format '{p}|{l}|{r}' |
    ForEach-Object { $_ -replace ' \(\*\)$', '' } | Sort-Object -Unique |
    ForEach-Object {
        if ($_ -match '^([\w-]+) v([^ |]+)\|([^|]*)\|(.*)$') {
            $name, $version, $license, $repository = $Matches[1..4]
            $crate = "$name-$version"
            $source = Get-Item "$cargoHome/registry/src/*/$crate"
            $files = Get-ChildItem -LiteralPath $source.FullName |
                Where-Object Name -Match '^(licen[cs]e|copying|copyright|notice)'
            if ($files) {
                $dest = New-Item -ItemType Directory (Join-Path $licenses $crate)
                Copy-Item -LiteralPath $files.FullName -Destination $dest -Recurse
            }
            "$crate | $license | https://crates.io/crates/$name/$version | $repository"
        }
    } | Set-Content (Join-Path $licenses 'dependencies.txt')

$zip = "$($stage.FullName).zip"
Compress-Archive -Path "$stage/*" -DestinationPath $zip
$expanded = Join-Path $env:RUNNER_TEMP "$env:DEMO_ZIP-unpacked"
Expand-Archive -LiteralPath $zip -DestinationPath $expanded
$app = Join-Path $expanded $exe
$stdout = Join-Path $env:RUNNER_TEMP 'demo-stdout.txt'
$stderr = Join-Path $env:RUNNER_TEMP 'demo-stderr.txt'
$launch = @{
    FilePath = $app
    WorkingDirectory = $expanded
    PassThru = $true
    NoNewWindow = $true
    RedirectStandardOutput = $stdout
    RedirectStandardError = $stderr
}
if (!$isSlint) { $launch.ArgumentList = '--headless' }
$process = Start-Process @launch
try {
    if ($isSlint) {
        $deadline = (Get-Date).AddSeconds(30)
        do {
            Start-Sleep -Milliseconds 250
            $process.Refresh()
        } until ($process.HasExited -or $process.MainWindowHandle -ne 0 -or (Get-Date) -ge $deadline)
        if ($process.HasExited -or $process.MainWindowHandle -eq 0) { throw 'Slint did not open a window' }
        Start-Sleep -Seconds 2
        if (!$process.CloseMainWindow()) { throw 'Slint did not stay open for the smoke test' }
    }
    if (!$process.WaitForExit(30000)) { throw 'Demo did not exit in time' }
    if ($process.ExitCode -ne 0) { throw "Demo exited with code $($process.ExitCode)" }
    if (!$isSlint -and !(Select-String -Path $stdout -SimpleMatch -Quiet 'GPUI initialized without a window')) {
        throw 'GPUI headless initialization message was missing'
    }
    Write-Host "$exe passed the smoke test from the extracted ZIP"
    Get-FileHash -Algorithm SHA256 $zip | Format-List
} finally {
    if (!$process.HasExited) { $process.Kill() }
    Get-Content $stdout, $stderr
}
