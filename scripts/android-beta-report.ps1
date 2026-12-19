# Collect evidence from a local run. No deployment or device access.
$ErrorActionPreference='Stop'
Push-Location "$PSScriptRoot/.."
try {
    $out='artifacts/v274'
    $reports='apps/android/android/native/build/reports'
    foreach($log in 'api','ui','build','lint') {
        if(!(Select-String -Quiet -Path "$out/$log.log" -Pattern '^BUILD SUCCESSFUL')){throw "Check $log.log"}
    }
    $checks=foreach($name in 'NativeUiTest','SessionTest','GameLogicTest','GameParityUiTest','RestorationUiTest','TransferTest','MediaParityTest'){
        $suite=([xml](Get-Content -Raw "$out/TEST-com.dorham.chat.$name.xml")).testsuite
        if([int]$suite.skipped -or [int]$suite.errors -or [int]$suite.failures -or [int]$suite.tests -lt 1){throw "Incomplete $name"}
        [ordered]@{suite=$name;passed=[int]$suite.tests;cases=@($suite.testcase.name);startedUtc=$suite.timestamp}
    }
    $builds=foreach($suffix in @('','-arm64-v8a')){
        $info=Get-Content -Raw "$out/upgrade$suffix.json"|ConvertFrom-Json
        $apk=Get-Item "$out/Dorham-2.7.4-Android$suffix.apk"
        if((Get-FileHash $apk.FullName).Hash -ne $info.SHA256){throw 'APK digest mismatch'}
        if($info.From -ne '2.7.3' -or $info.To -ne '2.7.4' -or !$info.Signer){throw 'Unexpected upgrade report'}
        $old=Get-Item "artifacts/v273/Dorham-2.7.3-Android$suffix.apk"
        [ordered]@{apk=$apk.Name;bytes=$apk.Length;previousBytes=$old.Length;upgrade=$info}
    }
    $lint=Get-Content "$reports/lint-results-debug.txt" -Tail 1
    if($lint -notmatch '^0 errors'){throw "Check lint results $lint"}
    Copy-Item "$reports/lint-results-debug.txt" -Destination $out
    foreach($screen in 'chat-fa','inbox-fa','login-fa','login-en','server-fa','server-en','profile-fa','notifications-fa'){
        Copy-Item "$reports/native-screens/$screen.png" -Destination $out
    }
    [ordered]@{
        status='Local 2.7.4 preview';appId='com.dorham.chat';baseline=(git rev-parse HEAD);localChanges=$true
        packages=@($builds);checks=@($checks);lint=$lint
        deviceTested=$false;physicalUpgradeTested=$false;featureParityVerified=$false;published=$false
        notes='Robolectric API 34/35 and local Go. Migration uses the 2.6.4 web bundle, simulated bridge, a software key and Kotlin DeviceSession on API 35. See apps/android/android/native/README.md for outstanding checks.'
    }|ConvertTo-Json -Depth 7|Set-Content "$out/verification.json" -Encoding utf8
} finally {
    Pop-Location
}
