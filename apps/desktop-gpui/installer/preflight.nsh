# package.mjs supplies the file names and SHA-256 digests as build defines.
# electron-builder includes this before its uninstaller and installer sections.
!include "LogicLib.nsh"
!include "WordFunc.nsh"
!define DORHAM_RECOVERY_DIR "$LOCALAPPDATA\com.dorham.chat\recovery"

!macro dorhamStop why
    MessageBox MB_OK|MB_ICONSTOP "${why}" /SD IDOK
    SetErrorLevel 1
    Abort
!macroend

# Never force-terminate a call or other processes in the installation folder.
# The current updater needs a brief grace period to flush drafts and exit.
!macro customCheckAppRunning
    Push $R0
    Push $R1
    StrCpy $R1 0
    ${Do}
        nsProcess::_FindProcess /NOUNLOAD "Dorham.exe"
        Pop $R0
        ${If} $R0 == 603
            ${ExitDo}
        ${EndIf}
        ${If} $R0 != 0
        ${OrIf} $R1 >= 100
            nsProcess::_Unload
            !insertmacro dorhamStop "Close Dorham from the notification area and try again."
        ${EndIf}
        Sleep 150
        IntOp $R1 $R1 + 1
    ${Loop}
    nsProcess::_Unload
    Pop $R1
    Pop $R0
!macroend

!macro customInit
    ${If} ${isDeleteAppData}
    ${OrIf} ${isForAllUsers}
        !insertmacro dorhamStop "This update keeps your profile and installs for the current Windows user."
    ${EndIf}
    ReadRegStr $R0 HKLM "${INSTALL_REGISTRY_KEY}" InstallLocation
    ${If} $R0 != ""
        !insertmacro dorhamStop "An all-users installation was found. This per-user update cannot replace it."
    ${EndIf}
    ${If} ${FileExists} "$INSTDIR\resources\app.asar"
        !insertmacro dorhamStop "First upgrade the older Electron client to Dorham 2.3.1 and open it once to migrate your profile."
    ${EndIf}

    ReadRegStr $R0 HKCU "${INSTALL_REGISTRY_KEY}" InstallLocation
    ReadRegStr $R1 HKCU "${UNINSTALL_REGISTRY_KEY}" DisplayVersion
    ReadRegStr $R2 HKCU "${UNINSTALL_REGISTRY_KEY}" UninstallString
    ${If} $R0 != ""
        ${If} $R0 != $INSTDIR
        ${OrIf} $R1 == ""
        ${OrIfNot} ${FileExists} "$INSTDIR\Dorham.exe"
        ${OrIfNot} ${FileExists} "$INSTDIR\${UNINSTALL_FILENAME}"
            !insertmacro dorhamStop "The previous installation is incomplete or moved. Repair it before upgrading."
        ${EndIf}
        StrCpy $R3 '"$INSTDIR\${UNINSTALL_FILENAME}"'
        StrLen $R4 $R3
        StrCpy $R2 $R2 $R4
        ${If} $R2 != $R3
            !insertmacro dorhamStop "The registered uninstaller does not match the previous Dorham directory."
        ${EndIf}
        ${VersionCompare} "$R1" "1.3.0" $R2
        ${If} $R2 == "2"
            !insertmacro dorhamStop "Open Dorham 2.3.1 first to migrate your earlier Windows profile."
        ${EndIf}
        ${VersionCompare} "$R1" "${VERSION}" $R2
        ${If} $R2 == "1"
            !insertmacro dorhamStop "A newer version of Dorham is already installed."
        ${EndIf}
    ${ElseIf} $R1 != ""
    ${OrIf} $R2 != ""
    ${OrIf} ${FileExists} "$INSTDIR\Dorham.exe"
        !insertmacro dorhamStop "The existing installation could not be verified. No changes were made to it."
    ${EndIf}

    # Store a complete offline recovery installer outside the runtime. Never
    # copy the profile or its credentials. Failure here precedes uninstall.
    ClearErrors
    SetOutPath "${DORHAM_RECOVERY_DIR}"
    ${If} ${Errors}
        !insertmacro dorhamStop "Windows could not create the Dorham recovery folder."
    ${EndIf}
    SetOverwrite try
    File "/oname=${DORHAM_RECOVERY_FILE}" "${BUILD_RESOURCES_DIR}\rollback.exe"
    SetOverwrite on
    ${StdUtils.HashFile} $R0 "SHA2-256" "${DORHAM_RECOVERY_DIR}\${DORHAM_RECOVERY_FILE}"
    ${If} $R0 != "${DORHAM_RECOVERY_HASH}"
        !insertmacro dorhamStop "The offline recovery installer could not be verified. The previous app is unchanged."
    ${EndIf}
    # Keep the working directory outside the old runtime while the previous
    # uninstaller runs. installSection sets $INSTDIR after that step.
    InitPluginsDir
    SetOutPath "$PLUGINSDIR"
!macroend

!macro dorhamCheckFile relative expected
    ${StdUtils.HashFile} $R0 "SHA2-256" "$INSTDIR\${relative}"
    ${If} $R0 != "${expected}"
        !insertmacro dorhamStop "Windows could not verify the installed files. To recover, run ${DORHAM_RECOVERY_DIR}\${DORHAM_RECOVERY_FILE}."
    ${EndIf}
!macroend

!macro customInstall
    !insertmacro dorhamCheckFile "Dorham.exe" "${DORHAM_CLIENT_HASH}"
    !insertmacro dorhamCheckFile "native\CaptureVideo.exe" "${DORHAM_VIDEO_HASH}"
    !insertmacro dorhamCheckFile "native\ShareAudio.exe" "${DORHAM_AUDIO_HASH}"
!macroend

!macro customUnInstall
    ${IfNot} ${isUpdated}
        ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Dorham"
        ${If} $R0 == '"$INSTDIR\Dorham.exe"'
            DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Dorham"
        ${EndIf}
    ${EndIf}
!macroend
