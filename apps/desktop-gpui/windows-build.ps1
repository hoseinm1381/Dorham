# Run in a fresh x64 PowerShell 7 process on Windows.
[CmdletBinding()]
param(
    [ValidateSet('Preview','Fixture','Tests')][string]$Mode = 'Preview',
    [switch]$Optimized,
    [switch]$Offline,
    [switch]$ReuseHelpers,
    [ValidatePattern('^[a-zA-Z0-9._-]{1,60}$')][string]$Folder = 'v2.5-preview-3'
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or ![Environment]::Is64BitProcess) { throw 'Use 64-bit PowerShell 7 on Windows.' }
if ($Folder -in '.', '..' -or $Folder.EndsWith('.')) { throw 'Choose a new folder name under artifacts.' }
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
Set-Location -LiteralPath $root
$build = Join-Path $root 'artifacts\v250'
$arch = 'x86_64-pc-windows-msvc'
$env:CARGO_BUILD_TARGET = $arch
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
$env:CARGO_BUILD_JOBS = '2'
$env:CARGO_TARGET_DIR = Join-Path $root $(if ($Optimized) {'artifacts\gpui-optimized'}else{'artifacts\gpui-target'})
$env:LK_CUSTOM_WEBRTC = Join-Path $build 'libwebrtc\win-x64-release'
$target = Join-Path $env:CARGO_TARGET_DIR $arch
$profile = if ($Optimized) {'release'} else {'debug'}
$target = Join-Path $target $profile
$manifest = Join-Path $PSScriptRoot 'Cargo.toml'
New-Item -ItemType Directory -Path $build -Force | Out-Null
if ($Optimized -and $Mode -ne 'Preview') {throw 'Use the debug target for the isolated fixtures.'}
function Invoke-DorhamTool([string]$Tool, [string[]]$Arguments) {
    & $Tool @Arguments
    if ($LASTEXITCODE -ne 0) {throw "$Tool exited with $LASTEXITCODE"}
}
function Expand-VerifiedDorhamArchive([string]$Name,[string]$Url,[string]$Checksum,[string]$Expected) {
    $file = Join-Path $build "$Name.zip"
    if (!(Test-Path -LiteralPath $file -PathType Leaf)) {
        if ($Offline) {throw "Offline build needs $file"}
        $part = "$file.$([guid]::NewGuid()).download"
        Invoke-WebRequest -Uri $Url -OutFile $part -MaximumRedirection 6
        if ((Get-FileHash -LiteralPath $part).Hash -ne $Checksum) {throw "Unexpected archive for $Name"}
        Move-Item -LiteralPath $part -Destination $file
    }
    if ((Get-FileHash -LiteralPath $file).Hash -ne $Checksum) {throw "Checksum mismatch in $file"}
    $dir = if ($Name -eq 'webrtc') {Join-Path $build 'libwebrtc'}else{Join-Path $build $Name}
    if (!(Test-Path -LiteralPath (Join-Path $dir $Expected) -PathType Leaf)) {
        New-Item -ItemType Directory -Path $dir -Force | Out-Null
        Invoke-DorhamTool 'tar.exe' @('-xf',$file,'-C',$dir)
    }
    if (!(Test-Path -LiteralPath (Join-Path $dir $Expected) -PathType Leaf)) {throw "Missing $Expected after extraction"}
}
Expand-VerifiedDorhamArchive 'webrtc' 'https://github.com/livekit/rust-sdks/releases/download/webrtc-a6e4448/webrtc-win-x64-release.zip' '464C2AFF2FF84F78E08C205A21CFF82EF093A2532CF0BD800BB34347A0F0360C' 'win-x64-release\LICENSE.md'
$prepareArgs = @('apps/desktop-gpui/prepare-native.mjs')
if ($Offline) {$prepareArgs += '--offline'}
Invoke-DorhamTool 'node.exe' $prepareArgs
if ($Mode -ne 'Preview') {
    Expand-VerifiedDorhamArchive 'livekit' 'https://github.com/livekit/livekit/releases/download/v1.14.0/livekit_1.14.0_windows_amd64.zip' '9CB9013805B0F44DC03407661A966880DECC49B360C62D140357AB6B09842D1E' 'livekit-server.exe'
    Invoke-DorhamTool 'go.exe' @('-C','apps/api-go','build','-o',"$build\dorham.exe",'./cmd/dorham')
    Invoke-DorhamTool 'go.exe' @('-C','apps/api-go','build','-tags','dorham_fixture','-o',"$build\fixture-turn.exe",'./cmd/voice-fixture')
}
$action = if ($Mode -eq 'Tests') {'test'}else{'build'}
$cargoArgs = @($action,'--manifest-path',$manifest,'--locked','--message-format=json-render-diagnostics')
if ($Optimized) {$cargoArgs += '--release'}
if ($Offline) {$cargoArgs += '--offline'}
if ($Mode -eq 'Fixture') {$cargoArgs += @('--features','loopback-test')}
if ($Mode -eq 'Tests') {$cargoArgs += '--no-run'}
$record = $null
& cargo.exe @cargoArgs | ForEach-Object {
    if ($_ -match '"reason":"compiler-artifact"' -and $_ -match '"name":"dorham-native"') {
        $obj = ConvertFrom-Json -InputObject $_ -AsHashtable
        if ($obj.target.name -eq 'dorham-native' -and $obj.executable) { $record = $obj }
    }
}
if ($LASTEXITCODE -ne 0 -or !$record) {throw 'Cargo failed to produce the GPUI executable.'}
if ($Mode -eq 'Tests') {
    Invoke-DorhamTool 'node.exe' @('apps/desktop-gpui/verify.mjs',$record.executable,'--media','--overlay-fixture','--updater-fixture')
    return
}
if (!$ReuseHelpers) {& "$root\scripts\tauri-windows-build.ps1" -HelpersOnlyTarget $target}
$helpers = Join-Path $target 'native'
if ($ReuseHelpers -and $Optimized) {$helpers = Join-Path $root "artifacts\gpui-target\$arch\debug\native"}
if ($Mode -eq 'Fixture') {
    if ($record.features -notcontains 'loopback-test' -or $record.features -contains 'installed') {throw 'Unsafe fixture build'}
    Write-Output "Local fixture ready in $target"
    return
}
if ($record.features.Count -ne 0 -or $record.profile.test -or $record.executable -ne (Join-Path $target 'dorham-native.exe')) {
    throw 'Only an ordinary preview build can be packaged.'
}
$exe = Get-Item -LiteralPath $record.executable
if (!$exe.VersionInfo.IsPreRelease -or $exe.VersionInfo.ProductName -ne 'Dorham') { throw 'Expected a marked Dorham preview.' }
$destination = Join-Path $root "artifacts\$Folder"
if (Test-Path -LiteralPath $destination) { throw 'Destination already exists. Choose a new -Folder.' }
New-Item -ItemType Directory -Path "$destination\native","$destination\notices" | Out-Null
$preview = "$destination\Dorham-2.5-Preview.exe"
Copy-Item -LiteralPath $exe.FullName -Destination $preview
foreach ($file in 'CaptureVideo.exe','ShareAudio.exe','VoiceHotkey.exe') {
    Copy-Item -LiteralPath (Join-Path $helpers $file) -Destination "$destination\native\$file"
}
Copy-Item -LiteralPath "$root\LICENSE" -Destination "$destination\LICENSE.txt"
Copy-Item -LiteralPath "$PSScriptRoot\PREVIEW.md" -Destination "$destination\START-HERE.md"
Copy-Item -LiteralPath "$env:LK_CUSTOM_WEBRTC\LICENSE.md" -Destination "$destination\notices\WebRTC.md"
Copy-Item -LiteralPath "$root\artifacts\gpui-native\webrtc-sys-0.4.0\NOTICE.md" -Destination "$destination\notices\WebRTC-patches.md"
$registry = if ($env:CARGO_HOME) {$env:CARGO_HOME}else{Join-Path $HOME '.cargo'}
$icons = Get-Item -Path "$registry\registry\src\*\gpui-kit-assets-0.13.0\LICENSE-LUCIDE" | Select-Object -First 1
Copy-Item -LiteralPath $icons.FullName -Destination "$destination\notices\Lucide.txt"
$apache = Get-Item -Path "$registry\registry\src\*\serde-1.*\LICENSE-APACHE" | Select-Object -First 1
Copy-Item -LiteralPath $apache.FullName -Destination "$destination\notices\Apache-2.0.txt"
$hashes = Get-ChildItem -LiteralPath $destination -File -Recurse | Sort-Object FullName | ForEach-Object {
    $hash=(Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant()
    $hash+'  '+[IO.Path]::GetRelativePath($destination,$_.FullName).Replace('\','/')
}
$hashes | Set-Content -LiteralPath "$destination\SHA256SUMS.txt" -Encoding ascii
Write-Output "Portable $($exe.VersionInfo.ProductVersion) built in $destination"
Get-FileHash -LiteralPath $preview
