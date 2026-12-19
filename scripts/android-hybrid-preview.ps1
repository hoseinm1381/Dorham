# Local preview only. Requires the repository's offline Android tools and release key.
$ErrorActionPreference='Stop'
Push-Location "$PSScriptRoot/.."
$oldAbi=$env:DORHAM_ANDROID_ABI
try {
    if($env:DORHAM_KEYSTORE){throw 'Remove DORHAM_KEYSTORE before using the local DPAPI signer'}
    $version=(Get-Content apps/android/package.json -Raw | ConvertFrom-Json).version
    if($version -ne '2.8.1'){throw 'Review the previous version and output paths before updating the preview'}
    $out=(New-Item -ItemType Directory -Force artifacts/v281).FullName
    foreach($variant in @('universal','arm64-v8a')){
        $env:DORHAM_ANDROID_ABI=if($variant -eq 'universal'){$null}else{$variant}
        & .tools/gradle/gradle-8.14.3/bin/gradle.bat -p apps/android/android --offline --daemon --max-workers=1 --no-parallel '-Pkotlin.compiler.execution.strategy=in-process' --console=plain :app:assembleRelease
        if($LASTEXITCODE){throw "Build failed for $variant"}
        Copy-Item -LiteralPath apps/android/android/app/build/outputs/apk/release/app-release-unsigned.apk -Destination "$out/$variant.unaligned.apk"
    }
    & .tools/gradle/gradle-8.14.3/bin/gradle.bat --stop
    $tools=Join-Path $env:ANDROID_HOME 'build-tools/36.0.0'
    $key=(Resolve-Path .tools/signing/android-release).Path
    $secure=Get-Content -LiteralPath (Join-Path $key 'password.dpapi') | ConvertTo-SecureString
    try {
        $env:DORHAM_APK_SIGNING_PASSWORD=[pscredential]::new('dorham',$secure).GetNetworkCredential().Password
        foreach($variant in @('universal','arm64-v8a')){
            $suffix=if($variant -eq 'universal'){''}else{'-arm64-v8a'}
            $target=Join-Path $out "Dorham-$version-Android$suffix.apk"
            & "$tools/zipalign.exe" -f -P 16 4 "$out/$variant.unaligned.apk" "$out/$variant.aligned.apk"
            if($LASTEXITCODE){throw 'Alignment failed'}
            & "$tools/apksigner.bat" sign --ks "$key/dorham-release.p12" --ks-key-alias dorham --ks-pass env:DORHAM_APK_SIGNING_PASSWORD --key-pass env:DORHAM_APK_SIGNING_PASSWORD --out $target "$out/$variant.aligned.apk"
            if($LASTEXITCODE){throw 'Signing failed'}
        }
    }finally{Remove-Item Env:DORHAM_APK_SIGNING_PASSWORD -ErrorAction SilentlyContinue}
    foreach($suffix in @('','-arm64-v8a')){
        & ./scripts/verify-android-upgrade.ps1 -Previous "artifacts/v280/Dorham-2.8.0-Android$suffix.apk" -Candidate "$out/Dorham-$version-Android$suffix.apk" |
            ConvertTo-Json | Tee-Object -FilePath "$out/upgrade$suffix.json"
        & ./scripts/verify-android-upgrade.ps1 -Previous "artifacts/v264/android/Dorham-2.6.4-Android$suffix.apk" -Candidate "$out/Dorham-$version-Android$suffix.apk" |
            ConvertTo-Json | Tee-Object -FilePath "$out/upgrade264$suffix.json"
    }
} finally {
    $env:DORHAM_ANDROID_ABI=$oldAbi
    Pop-Location
}
