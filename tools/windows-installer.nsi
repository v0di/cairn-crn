Unicode true
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "Sections.nsh"
!include "nsDialogs.nsh"
!include "x64.nsh"

Name "Cairn ${CAIRN_VERSION}"
OutFile "${CAIRN_OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Cairn\${CAIRN_BUILD}"
RequestExecutionLevel user
CRCCheck force
SetCompressor /SOLID lzma
ShowUninstDetails show

Page custom UpdateOptions SaveUpdateOptions
Page components "" ValidateComponents
Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

!define CAIRN_UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Cairn-${CAIRN_BUILD}"
!define CAIRN_SHORTCUTS "$SMPROGRAMS\Cairn ${CAIRN_VERSION} (${CAIRN_BUILD})"
!define CAIRN_DESKTOP_SUFFIX "Cairn ${CAIRN_VERSION} (${CAIRN_BUILD})"

Var CairnStage
Var CairnIntegrated
Var AutoUpdate
Var UpdateCheckbox
Var InstalledMask
Var HandedOff
Var DesktopShortcut
Var MenuShortcut

!macro ProductFile Name Bit
    ${If} $HandedOff == 0
        ClearErrors
        File "${CAIRN_PAYLOAD}\${Name}"
        IfErrors 0 +2
        Call InstallFailure
        IntOp $InstalledMask $InstalledMask | ${Bit}
    ${EndIf}
!macroend

Section "-Prepare"
    Call ValidateComponents
    Call SelectShortcutLocations
    ${If} $AutoUpdate == 1
        InitPluginsDir
        DetailPrint "Checking the latest stable Cairn release..."
        SetOutPath "$PLUGINSDIR"
        ClearErrors
        File /oname=CairnSetupUpdate.exe "${CAIRN_PAYLOAD}\CairnSetupUpdate.exe"
        IfErrors 0 +2
        Call InstallFailure
        nsExec::ExecToStack /TIMEOUT=200000 '"$PLUGINSDIR\CairnSetupUpdate.exe" ${CAIRN_VERSION}'
        Pop $0
        Pop $1
        ${If} $0 == 10
            DetailPrint "The verified newer version was installed."
            StrCpy $HandedOff 1
        ${ElseIf} $0 == 20
            DetailPrint "The stable release could not be checked. Continuing with Cairn ${CAIRN_VERSION}."
        ${ElseIf} $0 != 0
            MessageBox MB_ICONSTOP|MB_OK "Cairn could not verify or install the newer version. No older version was installed. See the Cairn Releases page for manual installation." /SD IDOK
            SetErrorLevel 1
            Abort
        ${EndIf}
    ${EndIf}
    ${If} $HandedOff == 1
        Goto finished
    ${EndIf}
    IfFileExists "$INSTDIR\*.*" conflicting_path
    IfFileExists "$INSTDIR" conflicting_path
    ${If} $CairnIntegrated == 1
        ReadRegStr $0 HKCU "${CAIRN_UNINSTALL_KEY}" "InstallLocation"
        ${If} $0 != ""
            Goto conflicting_path
        ${EndIf}
    ${EndIf}
    StrCpy $0 "$INSTDIR.staging"
    IfFileExists "$0\*.*" conflicting_path
    IfFileExists "$0" conflicting_path
    ${GetParent} "$INSTDIR" $1
    ClearErrors
    CreateDirectory "$1"
    IfErrors conflicting_path
    System::Call 'kernel32::CreateDirectoryW(w "$0", p 0) i .r1'
    ${If} $1 == 0
        Goto conflicting_path
    ${EndIf}
    StrCpy $CairnStage $0
    ClearErrors
    SetOutPath "$CairnStage"
    IfErrors 0 finished
    Call InstallFailure
    Goto finished

conflicting_path:
    MessageBox MB_ICONSTOP|MB_OK "This Cairn build or destination already exists. Cairn preserved the existing files." /SD IDOK
    SetErrorLevel 1
    Abort
finished:
SectionEnd

Section "Wallet desktop app" Wallet
    !insertmacro ProductFile "cairn-wallet-desktop.exe" 1
SectionEnd

Section "Node desktop app" Node
    !insertmacro ProductFile "cairn-node-desktop.exe" 2
SectionEnd

Section "Miner desktop app" Miner
    !insertmacro ProductFile "cairn-miner-desktop.exe" 4
SectionEnd

Section "Command-line tools" Cli
    !insertmacro ProductFile "cairn.exe" 8
    !insertmacro ProductFile "cairn-node.exe" 8
    !insertmacro ProductFile "cairn-wallet.exe" 8
    !insertmacro ProductFile "cairn-miner.exe" 8
SectionEnd

Section "Create Start menu shortcuts" Menu
SectionEnd

Section /o "Create desktop shortcuts" Desktop
SectionEnd

!macro AppShortcut FileName Title Bit
    IntOp $0 $InstalledMask & ${Bit}
    ${If} $0 != 0
        ${If} $MenuShortcut == 1
            CreateShortCut "${CAIRN_SHORTCUTS}\Cairn ${Title}.lnk" "$INSTDIR\${FileName}"
        ${EndIf}
        ${If} $DesktopShortcut == 1
            CreateShortCut "$DESKTOP\${CAIRN_DESKTOP_SUFFIX} ${Title}.lnk" "$INSTDIR\${FileName}"
        ${EndIf}
    ${EndIf}
!macroend

Section "-Commit"
    ${If} $HandedOff == 1
        Goto finished
    ${EndIf}
    ClearErrors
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
    StrCpy $CairnStage ""

    ${If} $CairnIntegrated == 1
        SetOutPath "$INSTDIR"
        ClearErrors
        ${If} $MenuShortcut == 1
            IntOp $0 $InstalledMask & 7
            ${If} $0 != 0
                CreateDirectory "${CAIRN_SHORTCUTS}"
            ${EndIf}
        ${EndIf}
        !insertmacro AppShortcut "cairn-wallet-desktop.exe" "Wallet" 1
        !insertmacro AppShortcut "cairn-node-desktop.exe" "Node" 2
        !insertmacro AppShortcut "cairn-miner-desktop.exe" "Miner" 4
        IfErrors integration_failed
        WriteRegStr HKCU "${CAIRN_UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
        WriteRegStr HKCU "${CAIRN_UNINSTALL_KEY}" "DisplayName" "Cairn ${CAIRN_VERSION}"
        WriteRegStr HKCU "${CAIRN_UNINSTALL_KEY}" "DisplayVersion" "${CAIRN_VERSION}"
        WriteRegStr HKCU "${CAIRN_UNINSTALL_KEY}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
        IfErrors integration_failed
    ${EndIf}
    Goto finished
failed:
    Call InstallFailure
integration_failed:
    MessageBox MB_ICONSTOP|MB_OK "Cairn files were installed, but Windows shortcuts or application registration could not be completed." /SD IDOK
    SetErrorLevel 1
    Abort
finished:
    SetErrorLevel 0
SectionEnd

!macro ApplyChoice Section Bit
    IntOp $3 $1 & ${Bit}
    ${If} $3 == 0
        !insertmacro UnselectSection ${Section}
    ${Else}
        !insertmacro SelectSection ${Section}
    ${EndIf}
!macroend

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP|MB_OK "Cairn requires 64-bit Windows." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
    SetShellVarContext current
    StrCpy $CairnIntegrated 1
    StrCpy $AutoUpdate 1
    StrCpy $HandedOff 0
    StrCpy $InstalledMask 0
    IfSilent 0 +2
    StrCpy $AutoUpdate 0
    ${GetParameters} $0
    ClearErrors
    ${GetOptionsS} $0 "/NOUPDATE" $1
    ${IfNot} ${Errors}
        StrCpy $AutoUpdate 0
    ${EndIf}
    ClearErrors
    ${GetOptionsS} $0 "/NOINTEGRATION" $1
    ${IfNot} ${Errors}
        StrCpy $CairnIntegrated 0
    ${EndIf}
    ClearErrors
    ${GetOptionsS} $0 "/NOSTARTMENU" $1
    ${IfNot} ${Errors}
        !insertmacro UnselectSection ${Menu}
    ${EndIf}
    ClearErrors
    ${GetOptionsS} $0 "/DESKTOPSHORTCUT" $1
    ${IfNot} ${Errors}
        !insertmacro SelectSection ${Desktop}
    ${EndIf}
    ClearErrors
    ${GetOptionsS} $0 "/COMPONENTS=" $1
    ${IfNot} ${Errors}
        IntFmt $2 "%u" $1
        ${If} $2 != $1
        ${OrIf} $2 < 1
        ${OrIf} $2 > 15
            SetErrorLevel 1
            Abort
        ${EndIf}
        !insertmacro ApplyChoice ${Wallet} 1
        !insertmacro ApplyChoice ${Node} 2
        !insertmacro ApplyChoice ${Miner} 4
        !insertmacro ApplyChoice ${Cli} 8
    ${EndIf}
FunctionEnd

Function UpdateOptions
    nsDialogs::Create 1018
    Pop $0
    ${If} $0 == error
        Abort
    ${EndIf}
    ${NSD_CreateLabel} 0 0 100% 26u "Install Cairn ${CAIRN_VERSION}. Choose your apps and shortcuts on the next page."
    Pop $0
    ${NSD_CreateCheckbox} 0 35u 100% 14u "Automatically install the latest stable version if available"
    Pop $UpdateCheckbox
    ${NSD_SetState} $UpdateCheckbox $AutoUpdate
    ${NSD_CreateLabel} 12u 54u 91% 50u "Setup verifies the GitHub release download before running it. Your current apps and wallet data are preserved. Clear the checkbox if you want an offline installation."
    Pop $0
    nsDialogs::Show
FunctionEnd

Function SaveUpdateOptions
    ${NSD_GetState} $UpdateCheckbox $AutoUpdate
FunctionEnd

!macro CountChoice Section Bit
    SectionGetFlags ${Section} $1
    IntOp $1 $1 & ${SF_SELECTED}
    ${If} $1 != 0
        IntOp $2 $2 | ${Bit}
    ${EndIf}
!macroend

Function ValidateComponents
    StrCpy $2 0
    !insertmacro CountChoice ${Wallet} 1
    !insertmacro CountChoice ${Node} 2
    !insertmacro CountChoice ${Miner} 4
    !insertmacro CountChoice ${Cli} 8
    ${If} $2 == 0
        MessageBox MB_ICONSTOP|MB_OK "Select at least one Cairn app or the command-line tools." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
    ; The update helper receives only enumerated selections, via the child environment.
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_MASK", w "$2")'
FunctionEnd

Function SelectShortcutLocations
    SectionGetFlags ${Menu} $MenuShortcut
    IntOp $MenuShortcut $MenuShortcut & ${SF_SELECTED}
    SectionGetFlags ${Desktop} $DesktopShortcut
    IntOp $DesktopShortcut $DesktopShortcut & ${SF_SELECTED}
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_MENU", w "$MenuShortcut")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_DESKTOP", w "$DesktopShortcut")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_INTEGRATION", w "$CairnIntegrated")'
    InitPluginsDir
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_SCRATCH", w "$PLUGINSDIR")'
    ${If} $INSTDIR == "$LOCALAPPDATA\Programs\Cairn\${CAIRN_BUILD}"
        System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_DESTINATION", p 0)'
    ${Else}
        System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_DESTINATION", w "$INSTDIR")'
    ${EndIf}
FunctionEnd

!macro RemovePayload Root
    Delete "${Root}\cairn.exe"
    Delete "${Root}\cairn-node.exe"
    Delete "${Root}\cairn-wallet.exe"
    Delete "${Root}\cairn-miner.exe"
    Delete "${Root}\cairn-wallet-desktop.exe"
    Delete "${Root}\cairn-node-desktop.exe"
    Delete "${Root}\cairn-miner-desktop.exe"
    Delete "${Root}\LICENSE"
    Delete "${Root}\README.md"
    Delete "${Root}\SHA256SUMS"
!macroend

Function InstallFailure
    ${If} $CairnStage != ""
        SetOutPath "$TEMP"
        !insertmacro RemovePayload "$CairnStage"
        Delete "$CairnStage\Cairn.build"
        Delete "$CairnStage\Uninstall.exe"
        RMDir "$CairnStage"
    ${EndIf}
    MessageBox MB_ICONSTOP|MB_OK "Cairn could not complete installation. The previous installation was preserved." /SD IDOK
    SetErrorLevel 1
    Abort
FunctionEnd

Section "Uninstall"
    SetShellVarContext current
    ClearErrors
    FileOpen $0 "$INSTDIR\Cairn.build" r
    IfErrors unrecognized
    FileRead $0 $1
    FileClose $0
    StrCmp $1 "${CAIRN_BUILD}" 0 unrecognized
    ClearErrors
    !insertmacro RemovePayload "$INSTDIR"
    IfErrors busy
    ReadRegStr $0 HKCU "${CAIRN_UNINSTALL_KEY}" "InstallLocation"
    ${If} $0 == $INSTDIR
        Delete "${CAIRN_SHORTCUTS}\Cairn Wallet.lnk"
        Delete "${CAIRN_SHORTCUTS}\Cairn Node.lnk"
        Delete "${CAIRN_SHORTCUTS}\Cairn Miner.lnk"
        Delete "$DESKTOP\${CAIRN_DESKTOP_SUFFIX} Wallet.lnk"
        Delete "$DESKTOP\${CAIRN_DESKTOP_SUFFIX} Node.lnk"
        Delete "$DESKTOP\${CAIRN_DESKTOP_SUFFIX} Miner.lnk"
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
