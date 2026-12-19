# Test-only GPUI build on a NONINTERACTIVE window station. No files in Cargo's
# registry or the application tree are patched. The test never targets the active desktop.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    $raw = & cargo metadata --offline --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw 'Cannot read Cargo metadata' }
    $meta = $raw | ConvertFrom-Json
    $dep = $meta.packages | Where-Object { $_.name -eq 'gpui-fast-windows' -and $_.version -eq '0.1.23' }
    if (!$dep) { throw 'GPUI version changed. Recheck the test adapter.' }
    $src = Split-Path -Parent $dep.manifest_path
    $testRoot = Join-Path $meta.target_directory 'private-window-test'
    $adapter = Join-Path $testRoot 'window-adapter'
    $stage = Join-Path $testRoot 'app'
    $utf8 = [Text.UTF8Encoding]::new($false)
    foreach ($folder in @($adapter,$stage)) { [void](New-Item -ItemType Directory -Path $folder -Force) }
    if (!(Test-Path -LiteralPath "$adapter/src/platform.rs")) {
        foreach ($name in @('Cargo.toml','src','build.rs','resources','LICENSE','NOTICE')) {
            $component = Join-Path $src $name
            if (Test-Path -LiteralPath $component) {
                Copy-Item -LiteralPath $component -Destination $adapter -Recurse
            }
        }
    }
    # GPUI deliberately initializes without a GPU on service stations.
    # In this disposable test build, permit ONLY a noninteractive test child.
    $code = [IO.File]::ReadAllText((Join-Path $src 'src/platform.rs'))
    $visible = 'if !is_window_station_visible() {'
    if (!$code.Contains($visible)) { throw 'Unexpected window initialization code' }
    $code = $code.Replace($visible, 'if is_window_station_visible() || std::env::var("RLPASTE_PRIVATE_WINDOW").as_deref() != Ok("1") {')
    $platform = Join-Path $adapter 'src/platform.rs'
    if ([IO.File]::ReadAllText($platform) -cne $code) {
        [IO.File]::WriteAllText($platform,$code,$utf8)
    }
    foreach ($name in @('assets','Cargo.lock')) {
        Copy-Item -LiteralPath (Join-Path $root $name) -Destination $stage -Force -Recurse
    }
    $builder = [IO.File]::ReadAllText((Join-Path $root 'build.rs')).Replace('fn main() {','fn main() { println!("cargo:rustc-cfg=private_window_test");')
    $buildFile = Join-Path $stage 'build.rs'
    if (!(Test-Path -LiteralPath $buildFile) -or [IO.File]::ReadAllText($buildFile) -cne $builder) {
        [IO.File]::WriteAllText($buildFile,$builder,$utf8)
    }
    # Keep this adapter's build script and package fingerprints distinct from the release crate.
    $manifest = [IO.File]::ReadAllText((Join-Path $root 'Cargo.toml')).Replace('name = "rlpaste"', 'name = "rlpaste-window-test"') + @'

[[bin]]
name = "rlpaste-window-test"
path = "../../../src/main.rs"

[patch.crates-io]
gpui-fast-windows = { path = "../window-adapter" }
'@
    $toml = Join-Path $stage 'Cargo.toml'
    if (!(Test-Path -LiteralPath $toml) -or [IO.File]::ReadAllText($toml) -cne $manifest) {
        [IO.File]::WriteAllText($toml,$manifest,$utf8)
    }
    & cargo test --offline --manifest-path "$stage/Cargo.toml" --target-dir $meta.target_directory --features render-tests isolated_window_lifecycle -- --test-threads=1 --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'Private native window test failed' }
} finally { Pop-Location }
