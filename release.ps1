$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
if (Test-Path '.\target\cargo\bin\cargo.exe') {
    $env:RUSTUP_HOME = "$PSScriptRoot\target\rustup"
    $env:CARGO_HOME = "$PSScriptRoot\target\cargo"
    $env:PATH = "$env:CARGO_HOME\bin;$env:PATH"
}
$linkFlags = @()
if ((rustc -vV) -contains 'host: x86_64-pc-windows-gnu') {
    # The GNU linker may lose non-ASCII characters in Windows paths.
    $lld = Join-Path (rustc --print sysroot) 'lib\rustlib\x86_64-pc-windows-gnu\bin\rust-lld.exe'
    if (Test-Path -LiteralPath $lld) {
        $linkFlags = @("-Clinker=$lld", '-Clinker-flavor=ld.lld')
    }
}
function Invoke-BuildStep {
    param([string]$File, [string[]]$Parameters)
    $savedFlags = $env:CARGO_ENCODED_RUSTFLAGS
    try {
        if ($File -eq 'cargo') {
            # Keep local build and dependency paths out of Rust panic messages.
            $flags = if ($savedFlags) { $savedFlags -split [char]31 } elseif ($env:RUSTFLAGS) { $env:RUSTFLAGS -split '\s+' }
            $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
            $env:CARGO_ENCODED_RUSTFLAGS = (@($flags | Where-Object { $_ }) + $linkFlags + @(
                "--remap-path-prefix=$PSScriptRoot=."
                "--remap-path-prefix=$cargoHome=cargo"
            )) -join [char]31
        }
        & $File @Parameters
        if ($LASTEXITCODE -ne 0) { throw "$File failed ($LASTEXITCODE)" }
    } finally {
        $env:CARGO_ENCODED_RUSTFLAGS = $savedFlags
    }
}
New-Item -ItemType Directory -Force -Path dist | Out-Null
New-Item -ItemType Directory -Force -Path target/package | Out-Null
Invoke-BuildStep cargo @('test','--locked','--bin','peACEful')
Invoke-BuildStep cargo @('build','--locked','--release','--bin','peACEful','--bin','resources','--features','package')
Copy-Item -LiteralPath target/release/peACEful.exe -Destination target/package/peACEful.exe -Force
Invoke-BuildStep .\target\release\resources.exe @('target\package\peACEful.exe')
Invoke-BuildStep cargo @('test','--locked','--bin','deploy','--features','package')
Invoke-BuildStep cargo @('build','--locked','--release','--bin','deploy','--features','package')
Copy-Item -LiteralPath target/release/deploy.exe -Destination target/package/peACEful-Setup.exe -Force
Invoke-BuildStep .\target\release\resources.exe @('target\package\peACEful-Setup.exe')
$staged = Join-Path $PSScriptRoot 'target\部署验证\Program Files\peACEful\peACEful.exe'
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut("$PSScriptRoot\target\部署验证\测试桌面\peACEful.lnk")
if ($shortcut.TargetPath -ne $staged) { throw "Invalid desktop shortcut: $($shortcut.TargetPath)" }
$custom = (New-Object -ComObject WScript.Shell).CreateShortcut("$PSScriptRoot\target\安装向导验证\桌面\peACEful.lnk")
if ($custom.TargetPath -notlike "$PSScriptRoot\target\安装向导验证\自选 路径 *\peACEful.exe" -or
    $custom.WorkingDirectory -ne (Split-Path -Parent $custom.TargetPath) -or
    (Get-FileHash -LiteralPath $custom.TargetPath).Hash -ne (Get-FileHash target/package/peACEful.exe).Hash) {
    throw 'Custom path or shortcut mismatch'
}
if ((Get-FileHash $staged).Hash -ne (Get-FileHash target/package/peACEful.exe).Hash) { throw 'Payload mismatch' }
foreach ($name in @('peACEful.exe','peACEful-Setup.exe')) {
    $destination = Join-Path $PSScriptRoot "dist\$name"
    $newFile = Join-Path $PSScriptRoot "target\$name.new"
    Copy-Item -LiteralPath "target\package\$name" -Destination $newFile -Force
    if (Test-Path -LiteralPath $destination) {
        $backup = Join-Path $PSScriptRoot "target\$name.$([guid]::NewGuid()).previous"
        [IO.File]::Replace($newFile,$destination,$backup)
    } else {
        [IO.File]::Move($newFile,$destination)
    }
}
Get-ChildItem dist/*.exe | Select-Object Name, Length, @{Name='SHA256'; Expression={(Get-FileHash $_.FullName).Hash}} | Format-List
