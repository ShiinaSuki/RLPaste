# Build and verify self-contained Windows x64 binaries without opening a desktop window.
[CmdletBinding()]
param(
    [switch] $Offline,
    [string] $OutputDirectory = "dist",
    [int] $Jobs = 8
)
$ErrorActionPreference = "Stop"
$target = 'x86_64-pc-windows-msvc'
$root = Split-Path -Parent $PSScriptRoot
$originalFlags = $env:CARGO_ENCODED_RUSTFLAGS
$utf8 = [Text.UTF8Encoding]::new($false)
Push-Location -LiteralPath $root
try {
    # Rust includes source paths in panic locations. Keep developer and checkout
    # names out of published binaries, including when a path contains spaces.
    $rustFlags = @('-C', 'target-feature=+crt-static')
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
    $rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $HOME '.rustup' }
    foreach ($mapping in @(
        @{ Source = $HOME; Target = '/home' }
        @{ Source = $cargoHome; Target = '/cargo' }
        @{ Source = $rustupHome; Target = '/rustup' }
        @{ Source = $root; Target = '/rlpaste' }
    )) {
        $basePath = [IO.Path]::GetFullPath($mapping.Source).TrimEnd('\','/')
        $rustFlags += "--remap-path-prefix=$basePath=$($mapping.Target)"
        $rustFlags += "--remap-path-prefix=$($basePath.Replace('\','/'))=$($mapping.Target)"
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $rustFlags -join [char]31
    $flags = @('--locked')
    if ($Offline) { $flags += '--offline' }
    & cargo build --target $target --release -j $Jobs @flags
    if ($LASTEXITCODE -ne 0) { throw "Cargo build failed" }
    $metaText = & cargo metadata --filter-platform $target --format-version 1 @flags
    if ($LASTEXITCODE -ne 0) { throw "Cargo metadata failed" }
    $metadata = $metaText | ConvertFrom-Json
    $version = ($metadata.packages | Where-Object { $_.name -eq 'rlpaste' }).version
    $binary = Join-Path $metadata.target_directory "$target\release\rlpaste.exe"
    $out = New-Item -ItemType Directory -Force -Path $OutputDirectory
    $exe = Join-Path $out.FullName 'RLPaste.exe'
    Copy-Item -LiteralPath $binary -Destination $exe -Force
    # Both manuals work offline without the repository's screenshots.
    Copy-Item -LiteralPath 'docs/guide.en.md' -Destination (Join-Path $out.FullName 'README.md') -Force
    Copy-Item -LiteralPath 'docs/guide.md' -Destination (Join-Path $out.FullName 'README.zh-CN.md') -Force
    $notices = Join-Path $out.FullName 'THIRD-PARTY-NOTICES.txt'
    $about = [Text.StringBuilder]::new()
    [void]$about.AppendLine("RLPaste $version | Third-party software and font notices")
    [void]$about.AppendLine("The following list includes the Windows target and build dependencies.")
    [void]$about.AppendLine()
    [void]$about.AppendLine([IO.File]::ReadAllText((Resolve-Path -LiteralPath 'assets\fonts\Outfit-OFL.txt').Path))
    $allLicenses = [ordered]@{}
    $identities = @{}
    foreach ($pkg in ($metadata.packages | Sort-Object name,version)) {
        if (-not $pkg.source) { continue }
        $base = Split-Path -Parent $pkg.manifest_path
        $licFiles = @(Get-ChildItem -LiteralPath $base -File | Where-Object {
            $_.Name -match '^(LICENSE|LICENCE|UNLICENSE|NOTICE|COPYING|COPYRIGHT)([-_.].*)?$'
        } | Sort-Object Name)
        $label = "$($pkg.name) $($pkg.version)"
        [void]$about.AppendLine("$label | $($pkg.license) | $($pkg.repository)")
        if ($licFiles.Count -eq 0) {
            [void]$about.AppendLine("Authors listed in package metadata: $($pkg.authors -join ', ')")
            [void]$about.AppendLine("License terms are included in the corresponding MIT or Apache license texts below.")
        }
        foreach ($file in $licFiles) {
            $body = [IO.File]::ReadAllText($file.FullName).Trim()
            if (-not $body) { continue }
            if (-not $allLicenses.Contains($body)) {
                $allLicenses[$body] = $allLicenses.Count + 1
                $identities[$body] = [Collections.Generic.List[string]]::new()
            }
            $identities[$body].Add($label)
            [void]$about.AppendLine("    $($file.Name) [$($allLicenses[$body])]")
        }
    }
    foreach ($entry in $allLicenses.GetEnumerator()) {
        [void]$about.AppendLine()
        [void]$about.AppendLine("----- [$($entry.Value)] $($identities[$entry.Key] -join ', ') -----")
        [void]$about.AppendLine($entry.Key)
    }
    [IO.File]::WriteAllText($notices, $about.ToString(), $utf8)

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $bundles = @()
    foreach ($edition in @('Windows','Portable')) {
        $fileName = "RLPaste-$version-$edition-x64.zip"
        $path = Join-Path $out.FullName $fileName
        # An explicit allowlist keeps clipboard data, local logs and development files out.
        $handle = [IO.File]::Open($path,[IO.FileMode]::Create)
        try {
            $zip = [IO.Compression.ZipArchive]::new($handle,[IO.Compression.ZipArchiveMode]::Create,$true)
            try {
                foreach ($file in @('RLPaste.exe','README.md','README.zh-CN.md','THIRD-PARTY-NOTICES.txt')) {
                    [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                        $zip, (Join-Path $out.FullName $file), $file, [IO.Compression.CompressionLevel]::Optimal)
                }
                if ($edition -eq 'Portable') { [void]$zip.CreateEntry('portable.flag') }
            } finally { $zip.Dispose() }
        } finally { $handle.Dispose() }
        $zip = [IO.Compression.ZipFile]::OpenRead($path)
        try {
            $reader = $zip.GetEntry('RLPaste.exe').Open()
            try {
                $digest = (Get-FileHash -InputStream $reader -Algorithm SHA256).Hash
                if ($digest -ne (Get-FileHash -LiteralPath $exe).Hash) { throw "ZIP verification failed" }
            } finally { $reader.Dispose() }
            if (($edition -eq 'Portable') -ne ($null -ne $zip.GetEntry('portable.flag'))) {
                throw "Unexpected edition flag"
            }
            Write-Output "$fileName verified"
        } finally { $zip.Dispose() }
        $bundles += $path
    }
    $hashes = foreach ($file in (@($exe) + $bundles)) {
        "$((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant())  $(Split-Path -Leaf $file)"
    }
    [IO.File]::WriteAllLines((Join-Path $out.FullName 'SHA256SUMS.txt'),[string[]]$hashes,$utf8)
    Write-Output $hashes
} finally {
    if ($null -eq $originalFlags) {
        [Environment]::SetEnvironmentVariable('CARGO_ENCODED_RUSTFLAGS', $null, 'Process')
    } else {
        $env:CARGO_ENCODED_RUSTFLAGS = $originalFlags
    }
    Pop-Location
}
