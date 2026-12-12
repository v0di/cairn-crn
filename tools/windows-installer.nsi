Unicode true
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"

Name "Cairn ${CAIRN_VERSION}"
OutFile "${CAIRN_OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Cairn\${CAIRN_BUILD}"
RequestExecutionLevel user
CRCCheck force
SetCompressor /SOLID lzma
ShowUninstDetails show

Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

!define CAIRN_UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Cairn-${CAIRN_BUILD}"
!define CAIRN_SHORTCUTS "$SMPROGRAMS\Cairn ${CAIRN_VERSION} (${CAIRN_BUILD})"

Var CairnStage
Var CairnIntegrated

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP|MB_OK "Cairn requires 64-bit Windows." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
    SetShellVarContext current
    StrCpy $CairnIntegrated 1
    ${GetParameters} $0
    ClearErrors
    ${GetOptionsS} $0 "/NOINTEGRATION" $1
    ${IfNot} ${Errors}
        StrCpy $CairnIntegrated 0
    ${EndIf}
FunctionEnd

Section "Cairn Wallet, Node and Miner"
    IfFileExists "$INSTDIR\*.*" conflicting_path
    IfFileExists "$INSTDIR" conflicting_path
    StrCpy $CairnStage "$INSTDIR.staging"
    IfFileExists "$CairnStage\*.*" conflicting_path
    IfFileExists "$CairnStage" conflicting_path

    ClearErrors
    SetOutPath "$CairnStage"
    IfErrors failed
    File "${CAIRN_PAYLOAD}\cairn.exe"
    File "${CAIRN_PAYLOAD}\cairn-node.exe"
    File "${CAIRN_PAYLOAD}\cairn-wallet.exe"
    File "${CAIRN_PAYLOAD}\cairn-miner.exe"
    File "${CAIRN_PAYLOAD}\cairn-wallet-desktop.exe"
    File "${CAIRN_PAYLOAD}\cairn-node-desktop.exe"
    File "${CAIRN_PAYLOAD}\cairn-miner-desktop.exe"
    File "${CAIRN_PAYLOAD}\LICENSE"
    File "${CAIRN_PAYLOAD}\README.md"
    File "${CAIRN_PAYLOAD}\SHA256SUMS"
    IfErrors failed
    FileOpen $0 "$CairnStage\Cairn.build" w
    IfErrors failed
    FileWrite $0 "${CAIRN_BUILD}"
    FileClose $0
    IfErrors failed
    WriteUninstaller "$CairnStage\Uninstall.exe"
    IfErrors failed
    SetOutPath "$TEMP"
    Rename "$CairnStage" "$INSTDIR"
    IfErrors failed

    ${If} $CairnIntegrated == 1
        SetOutPath "$INSTDIR"
        ClearErrors
        CreateDirectory "${CAIRN_SHORTCUTS}"
        CreateShortCut "${CAIRN_SHORTCUTS}\Cairn Wallet.lnk" "$INSTDIR\cairn-wallet-desktop.exe"
        CreateShortCut "${CAIRN_SHORTCUTS}\Cairn Node.lnk" "$INSTDIR\cairn-node-desktop.exe"
        CreateShortCut "${CAIRN_SHORTCUTS}\Cairn Miner.lnk" "$INSTDIR\cairn-miner-desktop.exe"
        IfErrors integration_failed
        WriteRegStr HKCU "${CAIRN_UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
        WriteRegStr HKCU "${CAIRN_UNINSTALL_KEY}" "DisplayName" "Cairn ${CAIRN_VERSION}"
        WriteRegStr HKCU "${CAIRN_UNINSTALL_KEY}" "DisplayVersion" "${CAIRN_VERSION}"
        WriteRegStr HKCU "${CAIRN_UNINSTALL_KEY}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
        IfErrors integration_failed
    ${EndIf}
    Goto finished

conflicting_path:
    MessageBox MB_ICONSTOP|MB_OK "Choose a new installation directory. Cairn will preserve the existing files." /SD IDOK
    SetErrorLevel 1
    Abort
failed:
    MessageBox MB_ICONSTOP|MB_OK "Cairn could not complete installation. The previous installation was preserved." /SD IDOK
    SetErrorLevel 1
    Abort
integration_failed:
    MessageBox MB_ICONSTOP|MB_OK "The Cairn files were installed, but Windows shortcuts or application registration could not be completed." /SD IDOK
    SetErrorLevel 1
    Abort
finished:
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    ClearErrors
    FileOpen $0 "$INSTDIR\Cairn.build" r
    IfErrors unrecognized
    FileRead $0 $1
    FileClose $0
    StrCmp $1 "${CAIRN_BUILD}" 0 unrecognized
    ClearErrors
    Delete "$INSTDIR\cairn.exe"
    Delete "$INSTDIR\cairn-node.exe"
    Delete "$INSTDIR\cairn-wallet.exe"
    Delete "$INSTDIR\cairn-miner.exe"
    Delete "$INSTDIR\cairn-wallet-desktop.exe"
    Delete "$INSTDIR\cairn-node-desktop.exe"
    Delete "$INSTDIR\cairn-miner-desktop.exe"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\README.md"
    Delete "$INSTDIR\SHA256SUMS"
    IfErrors busy
    ReadRegStr $0 HKCU "${CAIRN_UNINSTALL_KEY}" "InstallLocation"
    ${If} $0 == $INSTDIR
        Delete "${CAIRN_SHORTCUTS}\Cairn Wallet.lnk"
        Delete "${CAIRN_SHORTCUTS}\Cairn Node.lnk"
        Delete "${CAIRN_SHORTCUTS}\Cairn Miner.lnk"
        RMDir "${CAIRN_SHORTCUTS}"
        DeleteRegKey HKCU "${CAIRN_UNINSTALL_KEY}"
    ${EndIf}
    Delete "$INSTDIR\Cairn.build"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    Goto finished
busy:
    MessageBox MB_ICONSTOP|MB_OK "Close the running Cairn applications and try uninstalling again." /SD IDOK
    SetErrorLevel 1
    Abort
unrecognized:
    MessageBox MB_ICONSTOP|MB_OK "This folder does not match the Cairn installation." /SD IDOK
    SetErrorLevel 1
    Abort
finished:
SectionEnd
