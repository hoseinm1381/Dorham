param(
    [Parameter(Mandatory)][string]$Previous,
    [Parameter(Mandatory)][string]$Candidate,
    [switch]$Native,
    [switch]$PreviousNative,
    [string]$BuildTools = "$env:ANDROID_HOME/build-tools/36.0.0"
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Read-DorhamApk([string]$Path, [bool]$NativeOnly=$false) {
    $apk = (Resolve-Path -LiteralPath $Path).Path
    $cert = & "$BuildTools/apksigner.bat" verify --print-certs $apk
    if ($LASTEXITCODE) { throw "Invalid signature on $apk" }
    $digest = @($cert | Where-Object { $_ -match '^Signer #\d+ certificate SHA-256 digest:' })
    if ($digest.Count -ne 1) { throw 'Expected one signing certificate' }
    $badging = & "$BuildTools/aapt.exe" dump badging $apk
    if ($LASTEXITCODE -or $badging[0] -notmatch "^package: name='com\.dorham\.chat' versionCode='(\d+)' versionName='([^']+)'") {
        throw "Wrong application identity on $apk"
    }
    $code = [long]$Matches[1]
    $version = $Matches[2]
    $sdk = $badging | Where-Object { $_ -like 'sdkVersion:*' }
    $abi = $badging | Where-Object { $_ -like 'native-code:*' }
    if (!$sdk -or !$abi) { throw 'Missing SDK or native libraries' }
    $archive = [IO.Compression.ZipFile]::OpenRead($apk)
    try {
        if ($NativeOnly) {
            if ($archive.Entries.FullName -match '^assets/(public/|capacitor)|\.(html|js|css)$') { throw 'Web assets found in native package' }
            $seen = @{}
            foreach ($entry in $archive.Entries | Where-Object FullName -Match '^classes\d*\.dex$') {
                $reader = [IO.StreamReader]::new($entry.Open(),[Text.Encoding]::ASCII)
                try { $dex = $reader.ReadToEnd() } finally { $reader.Dispose() }
                if ($dex.Contains('Lcom/getcapacitor/') -or $dex.Contains('Lorg/apache/cordova/')) { throw 'Hybrid bridge found in native package' }
                foreach ($marker in @('Lcom/dorham/chat/MainActivity;', 'Lcom/dorham/chat/DeviceSession;', 'dorham.refresh.v1', 'dorham.secrets')) {
                    if ($dex.Contains($marker)) { $seen[$marker]=$true }
                }
            }
            if ($seen.Count -ne 4) { throw 'Native activity or session compatibility markers missing' }
        } else {
            $reader = [IO.StreamReader]::new($archive.GetEntry('assets/capacitor.config.json').Open())
            try { $config = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
            if ($config.server.hostname -ne 'localhost' -or $config.server.androidScheme -ne 'https' -or $config.server.url) {
                throw 'Local storage origin changed, review migration before shipping'
            }
            if (!$archive.GetEntry('assets/public/index.html')) { throw 'Missing fallback client' }
        }
    } finally { $archive.Dispose() }
    [pscustomobject]@{ Code=$code; Version=$version; Signer=$digest[0]; SDK=$sdk; ABI=$abi }
}

$old = Read-DorhamApk $Previous $PreviousNative.IsPresent
$new = Read-DorhamApk $Candidate $Native.IsPresent
if ($old.Signer -ne $new.Signer) { throw 'Release key changed' }
if ($new.Code -le $old.Code) { throw 'Version code must increase' }
if ($old.SDK -ne $new.SDK -or $old.ABI -ne $new.ABI) { throw 'Supported devices changed' }
$expected = (Get-Content "$PSScriptRoot/../apps/android/package.json" -Raw | ConvertFrom-Json).version
if ($new.Version -ne $expected) { throw 'Package version mismatch' }
if ((Get-Item -LiteralPath $Candidate).Length -gt 157286400) { throw 'Updater size limit exceeded' }
& "$BuildTools/zipalign.exe" -c -P 16 4 $Candidate
if ($LASTEXITCODE) { throw 'APK alignment failed' }
[pscustomobject]@{
    From=$old.Version; To=$new.Version; OldCode=$old.Code; NewCode=$new.Code
    Signer=$new.Signer; ABI=$new.ABI; SDK=$new.SDK; SHA256=(Get-FileHash -LiteralPath $Candidate).Hash
}
