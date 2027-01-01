Unicode true
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "Sections.nsh"
!include "nsDialogs.nsh"
!include "x64.nsh"
!include "WordFunc.nsh"

Name "Cairn"
Caption "Cairn Setup"
VIProductVersion "${CAIRN_VERSION}.0"
VIAddVersionKey "ProductName" "Cairn Setup"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Cairn contributors"
VIAddVersionKey "FileDescription" "Cairn Windows Setup"
VIAddVersionKey "FileVersion" "${CAIRN_VERSION}"
VIAddVersionKey "ProductVersion" "${CAIRN_VERSION}"
OutFile "${CAIRN_OUTPUT}"
!ifdef CAIRN_INSTALL_FIXTURE
    !define CAIRN_DEFAULT "$TEMP\Cairn Setup Fixture\Current"
!else
    !define CAIRN_DEFAULT "$LOCALAPPDATA\Programs\Cairn\Current"
!endif
InstallDir "${CAIRN_DEFAULT}"
RequestExecutionLevel user
CRCCheck force
SetCompressor /SOLID lzma
ShowUninstDetails show

Page custom UpdateOptions SaveUpdateOptions
Page components "" ValidateComponents
Page directory UpgradeDirectory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

!ifdef CAIRN_INSTALL_FIXTURE
    !define CAIRN_UNINSTALL_ROOT "Software\CairnInstallerFixture\Uninstall"
!else
    !define CAIRN_UNINSTALL_ROOT "Software\Microsoft\Windows\CurrentVersion\Uninstall"
!endif
!define CAIRN_KEY "${CAIRN_UNINSTALL_ROOT}\Cairn-$Registration"

Var CairnStage
Var Integrate
Var AutoUpdate
Var UpdateCheckbox
Var RemoveButton
Var Mask
Var HandedOff
Var DesktopShortcut
Var MenuShortcut
Var Registration
Var ShortcutVersion
Var PreviousBuild
Var PreviousVersion
Var OpenedBuild
Var TargetState
Var FindPrevious
Var ExplicitDirectory

!macro SetupLock
    System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\Cairn.WindowsSetup") p .r0 ?e'
    Pop $1
    ${If} $0 == 0
    ${OrIf} $1 == 183
        MessageBox MB_ICONSTOP|MB_OK "Another Cairn Setup or uninstall is running. Close it and try again." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
    ; Windows closes the mutex handle when Setup exits.
!macroend

!macro ProductFile Name
    ${If} $HandedOff == 0
        ClearErrors
        File "${CAIRN_PAYLOAD}\${Name}"
        IfErrors 0 +2
        Call InstallFailure
    ${EndIf}
!macroend

Section "-Prepare"
    Call ValidateComponents
    Call SelectShortcutLocations
    ${If} $AutoUpdate == 1
        DetailPrint "Checking the latest stable Cairn release..."
        SetOutPath "$PLUGINSDIR"
        ClearErrors
        File "${CAIRN_PAYLOAD}\CairnSetupUpdate.exe"
        IfErrors 0 +2
        Call InstallFailure
        nsExec::ExecToStack /TIMEOUT=200000 '"$PLUGINSDIR\CairnSetupUpdate.exe" ${CAIRN_VERSION}'
        Pop $0
        Pop $1
        ${If} $0 == 10
            DetailPrint "Installed the verified Cairn $1 update."
            StrCpy $HandedOff 1
            Goto finished
        ${ElseIf} $0 == 20
            DetailPrint "The stable release could not be checked. Continuing with Cairn ${CAIRN_VERSION}."
        ${ElseIf} $0 != 0
            MessageBox MB_ICONSTOP|MB_OK "Cairn could not verify or install the newer version. Close any running Cairn apps and try again, or download Setup from Cairn Releases." /SD IDOK
            SetErrorLevel 1
            Abort
        ${EndIf}
    ${EndIf}

    !insertmacro SetupLock
    StrCpy $FindPrevious 0
    Call InspectTarget
    ${If} $OpenedBuild != ""
    ${AndIf} $OpenedBuild != $PreviousBuild
        MessageBox MB_ICONSTOP|MB_OK "The selected installation changed while Setup was open. Restart Setup to load its current settings." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
    ${If} $TargetState == "Installed"
        ${VersionCompare} "$PreviousVersion" "${CAIRN_VERSION}" $0
        ${If} $0 == 1
            MessageBox MB_ICONSTOP|MB_OK "A newer Cairn version is installed here. Use its installer or a later version." /SD IDOK
            SetErrorLevel 1
            Abort
        ${EndIf}
        DetailPrint "Cairn $PreviousVersion to ${CAIRN_VERSION} in $INSTDIR"
    ${ElseIf} $TargetState != "New"
        Goto conflicting_path
    ${EndIf}
    ${If} $Integrate == 1
    ${AndIf} $PreviousBuild == ""
        ReadRegStr $0 HKCU "${CAIRN_KEY}" "InstallLocation"
        ${If} $0 != ""
        ${AndIf} $0 != $INSTDIR
            IfFileExists "$0\Cairn.build" conflicting_path
        ${EndIf}
    ${EndIf}
    ${GetParent} "$INSTDIR" $1
    ClearErrors
    CreateDirectory "$1"
    IfErrors conflicting_path
    GetTempFileName $0 "$1"
    IfErrors conflicting_path
    Delete "$0"
    System::Call 'kernel32::CreateDirectoryW(w "$0", p 0) i .r1'
    StrCmp $1 0 conflicting_path
    StrCpy $CairnStage $0
    ClearErrors
    SetOutPath "$CairnStage"
    IfErrors 0 finished
    Call InstallFailure
    Goto finished
conflicting_path:
    MessageBox MB_ICONSTOP|MB_OK "Setup could not use this folder. Select a registered Cairn installation or an unused folder." /SD IDOK
    SetErrorLevel 1
    Abort
finished:
SectionEnd

Section "Wallet desktop app" Wallet
    !insertmacro ProductFile "cairn-wallet-desktop.exe"
SectionEnd

Section "Node desktop app" Node
    !insertmacro ProductFile "cairn-node-desktop.exe"
SectionEnd

Section "Miner desktop app" Miner
    !insertmacro ProductFile "cairn-miner-desktop.exe"
SectionEnd

Section "Command-line tools" Cli
    !insertmacro ProductFile "cairn.exe"
    !insertmacro ProductFile "cairn-node.exe"
    !insertmacro ProductFile "cairn-wallet.exe"
    !insertmacro ProductFile "cairn-miner.exe"
SectionEnd

Section "Create Start menu shortcuts" Menu
SectionEnd

Section /o "Create desktop shortcuts" Desktop
SectionEnd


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
    WriteINIStr "$CairnStage\Cairn.setup.ini" "Install" "Registration" "$Registration"
    WriteINIStr "$CairnStage\Cairn.setup.ini" "Install" "ShortcutVersion" "${CAIRN_VERSION}"
    WriteINIStr "$CairnStage\Cairn.setup.ini" "Install" "Version" "${CAIRN_VERSION}"
    IfErrors failed
    SetOutPath "$TEMP"
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_STAGE", w "$CairnStage")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_PREVIOUS", w "$PreviousBuild")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_PREVIOUS_VERSION", w "$PreviousVersion")'
    DetailPrint "Installing the selected Cairn components..."
    nsExec::ExecToLog '"$PLUGINSDIR\CairnInstallFiles.exe" commit'
    Pop $0
    StrCmp $0 0 0 failed
    RMDir "$CairnStage"
    StrCpy $CairnStage ""

    ${If} $Integrate == 1
        ClearErrors
        WriteRegStr HKCU "${CAIRN_KEY}" "InstallLocation" "$INSTDIR"
        WriteRegStr HKCU "${CAIRN_KEY}" "DisplayName" "Cairn ${CAIRN_VERSION}"
        WriteRegStr HKCU "${CAIRN_KEY}" "DisplayVersion" "${CAIRN_VERSION}"
        WriteRegStr HKCU "${CAIRN_KEY}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
        IfErrors integration_failed
        System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_OLD_LINK_VERSION", w "$ShortcutVersion")'
        System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_REMOVE_LINKS", w "0")'
        nsExec::ExecToLog '"$PLUGINSDIR\CairnInstallFiles.exe" shortcuts'
        Pop $0
        StrCmp $0 0 0 integration_failed
        ; Refresh Explorer's icon for the replaced binaries at their existing paths.
        System::Call 'shell32::SHChangeNotify(i 0x1000, i 5, w "$INSTDIR", p 0)'
    ${EndIf}
    Goto finished
failed:
    Call InstallFailure
integration_failed:
    MessageBox MB_ICONSTOP|MB_OK "Cairn files were installed, but Windows shortcuts or registration could not be updated. Run Setup again to repair them." /SD IDOK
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
    StrCpy $Integrate 1
    StrCpy $AutoUpdate 1
    StrCpy $HandedOff 0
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
        StrCpy $Integrate 0
    ${EndIf}
    InitPluginsDir
    SetOutPath "$PLUGINSDIR"
    ClearErrors
    File "${CAIRN_PAYLOAD}\CairnInstallFiles.exe"
    IfErrors 0 +2
    Call InstallFailure
    StrCpy $ExplicitDirectory 0
    System::Call 'kernel32::GetCommandLineW() w .r0'
    ClearErrors
    ${GetOptionsS} $0 "/D=" $1
    ${IfNot} ${Errors}
        StrCpy $ExplicitDirectory 1
    ${EndIf}
    StrCpy $FindPrevious 0
    ${If} $Integrate == 1
    ${AndIf} $ExplicitDirectory == 0
    ${AndIf} $INSTDIR == "${CAIRN_DEFAULT}"
        StrCpy $FindPrevious 1
    ${EndIf}
    Call InspectTarget
    StrCpy $OpenedBuild $PreviousBuild
    !ifdef CAIRN_INSTALL_FIXTURE
        IfSilent 0 test_uninstall_done
        ${GetParameters} $0
        ClearErrors
        ${GetOptionsS} $0 "/TESTUNINSTALL" $1
        ${IfNot} ${Errors}
            Call RunUninstall
            SetErrorLevel $0
            Quit
        ${EndIf}
        test_uninstall_done:
    !endif
    ${If} $TargetState == "Installed"
        ReadINIStr $1 "$PLUGINSDIR\target.ini" "Target" "Mask"
        !insertmacro ApplyChoice ${Wallet} 1
        !insertmacro ApplyChoice ${Node} 2
        !insertmacro ApplyChoice ${Miner} 4
        !insertmacro ApplyChoice ${Cli} 8
        ReadINIStr $1 "$PLUGINSDIR\target.ini" "Target" "Menu"
        !insertmacro ApplyChoice ${Menu} 1
        ReadINIStr $1 "$PLUGINSDIR\target.ini" "Target" "Desktop"
        !insertmacro ApplyChoice ${Desktop} 1
    ${EndIf}
    ${GetParameters} $0
    ClearErrors
    ${GetOptionsS} $0 "/NOSTARTMENU" $1
    ${IfNot} ${Errors}
        !insertmacro UnselectSection ${Menu}
    ${EndIf}
    ClearErrors
    ${GetOptionsS} $0 "/NODESKTOPSHORTCUT" $1
    ${IfNot} ${Errors}
        !insertmacro UnselectSection ${Desktop}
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

Function InspectTarget
    StrCpy $PreviousBuild ""
    StrCpy $PreviousVersion ""
    StrCpy $Registration "${CAIRN_BUILD}"
    StrCpy $ShortcutVersion "${CAIRN_VERSION}"
    StrCpy $TargetState "Occupied"
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_PATH", w "$INSTDIR")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_AUTOMATIC", w "$FindPrevious")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_INTEGRATION", w "$Integrate")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_RESULT", w "$PLUGINSDIR\target.ini")'
    nsExec::ExecToLog '"$PLUGINSDIR\CairnInstallFiles.exe" inspect'
    Pop $0
    ${If} $0 == 0
        ReadINIStr $TargetState "$PLUGINSDIR\target.ini" "Target" "State"
        ${If} $TargetState == "Installed"
            ReadINIStr $INSTDIR "$PLUGINSDIR\target.ini" "Target" "Path"
            ReadINIStr $PreviousBuild "$PLUGINSDIR\target.ini" "Target" "Build"
            ReadINIStr $PreviousVersion "$PLUGINSDIR\target.ini" "Target" "Version"
            ReadINIStr $Registration "$PLUGINSDIR\target.ini" "Target" "Registration"
            ReadINIStr $ShortcutVersion "$PLUGINSDIR\target.ini" "Target" "ShortcutVersion"
        ${EndIf}
    ${EndIf}
FunctionEnd

Function UpgradeDirectory
    ${If} $TargetState == "Installed"
        Abort
    ${EndIf}
FunctionEnd

Function UpdateOptions
    nsDialogs::Create 1018
    Pop $0
    ${If} $0 == error
        Abort
    ${EndIf}
    ${If} $TargetState == "Installed"
        ${If} $PreviousVersion == "${CAIRN_VERSION}"
            ${NSD_CreateLabel} 0 0 100% 32u "Repair Cairn ${CAIRN_VERSION} or change installed apps.$\r$\n$INSTDIR"
        ${Else}
            ${NSD_CreateLabel} 0 0 100% 32u "Installed version: $PreviousVersion    Setup version: ${CAIRN_VERSION}$\r$\n$INSTDIR"
        ${EndIf}
        Pop $0
        ${NSD_CreateButton} 0 110u 110u 16u "Uninstall Cairn"
        Pop $RemoveButton
        ${NSD_OnClick} $RemoveButton ConfirmUninstall
    ${Else}
        ${NSD_CreateLabel} 0 0 100% 26u "Install Cairn ${CAIRN_VERSION}. Choose your apps and shortcuts on the next page."
        Pop $0
    ${EndIf}
    ${NSD_CreateCheckbox} 0 35u 100% 14u "Automatically install the latest stable version if available"
    Pop $UpdateCheckbox
    ${NSD_SetState} $UpdateCheckbox $AutoUpdate
    ${NSD_CreateLabel} 12u 54u 91% 50u "Setup verifies the GitHub release download before running it. Your wallet and node data stay in place. Clear the checkbox for offline installation."
    Pop $0
    nsDialogs::Show
FunctionEnd

Function ConfirmUninstall
    Pop $0
    MessageBox MB_ICONEXCLAMATION|MB_YESNO|MB_DEFBUTTON2 "Uninstall Cairn $PreviousVersion from $INSTDIR?$\r$\n$\r$\nSetup will remove the installed apps, tools and shortcuts. Your wallets, node data and settings will remain." IDYES proceed
    Return
proceed:
    Call RunUninstall
    ${If} $0 == 0
        MessageBox MB_OK|MB_ICONINFORMATION "Cairn $PreviousVersion was uninstalled."
        Quit
    ${Else}
        MessageBox MB_OK|MB_ICONSTOP "Cairn could not be uninstalled. Close running apps and try again."
    ${EndIf}
FunctionEnd

Function RunUninstall
    StrCpy $FindPrevious 0
    Call InspectTarget
    ${If} $TargetState != "Installed"
    ${OrIf} $PreviousBuild != $OpenedBuild
        StrCpy $0 1
        Return
    ${EndIf}
    SetOutPath "$TEMP"
    ClearErrors
    ; Run the uninstaller copy directly and wait for its real exit status.
    ; The original can then be removed even while the copy is running.
    CopyFiles /SILENT "$INSTDIR\Uninstall.exe" "$PLUGINSDIR"
    ${If} ${Errors}
        StrCpy $0 1
        Return
    ${EndIf}
    ExecWait '"$PLUGINSDIR\Uninstall.exe" /S _?=$INSTDIR' $0
    ${If} ${Errors}
        StrCpy $0 1
    ${EndIf}
FunctionEnd

Function SaveUpdateOptions
    ${NSD_GetState} $UpdateCheckbox $AutoUpdate
FunctionEnd

!macro CountChoice Section Bit
    SectionGetFlags ${Section} $1
    IntOp $1 $1 & ${SF_SELECTED}
    ${If} $1 != 0
        IntOp $Mask $Mask | ${Bit}
    ${EndIf}
!macroend

Function ValidateComponents
    StrCpy $Mask 0
    !insertmacro CountChoice ${Wallet} 1
    !insertmacro CountChoice ${Node} 2
    !insertmacro CountChoice ${Miner} 4
    !insertmacro CountChoice ${Cli} 8
    ${If} $Mask == 0
        MessageBox MB_ICONSTOP|MB_OK "Select at least one Cairn app or the command-line tools." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_MASK", w "$Mask")'
FunctionEnd

Function SelectShortcutLocations
    SectionGetFlags ${Menu} $MenuShortcut
    IntOp $MenuShortcut $MenuShortcut & ${SF_SELECTED}
    SectionGetFlags ${Desktop} $DesktopShortcut
    IntOp $DesktopShortcut $DesktopShortcut & ${SF_SELECTED}
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_MENU", w "$MenuShortcut")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_DESKTOP", w "$DesktopShortcut")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_INTEGRATION", w "$Integrate")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_SCRATCH", w "$PLUGINSDIR")'
    ${If} $INSTDIR == "${CAIRN_DEFAULT}"
    ${AndIf} $ExplicitDirectory == 0
    ${AndIf} $TargetState != "Installed"
        System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_DESTINATION", p 0)'
    ${Else}
        System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_SETUP_DESTINATION", w "$INSTDIR")'
    ${EndIf}
FunctionEnd

!macro RemovePrograms Root
    Delete "${Root}\cairn.exe"
    Delete "${Root}\cairn-node.exe"
    Delete "${Root}\cairn-wallet.exe"
    Delete "${Root}\cairn-miner.exe"
    Delete "${Root}\cairn-wallet-desktop.exe"
    Delete "${Root}\cairn-node-desktop.exe"
    Delete "${Root}\cairn-miner-desktop.exe"
!macroend

!macro RemoveMetadata Root
    Delete "${Root}\LICENSE"
    Delete "${Root}\README.md"
    Delete "${Root}\SHA256SUMS"
    Delete "${Root}\Cairn.setup.ini"
!macroend

Function InstallFailure
    ${If} $CairnStage != ""
        SetOutPath "$TEMP"
        !insertmacro RemovePrograms "$CairnStage"
        !insertmacro RemoveMetadata "$CairnStage"
        Delete "$CairnStage\Cairn.build"
        Delete "$CairnStage\Uninstall.exe"
        RMDir "$CairnStage"
    ${EndIf}
    MessageBox MB_ICONSTOP|MB_OK "Cairn could not complete Setup. Close any running Cairn apps and try again. Setup checks for interrupted updates before replacing files." /SD IDOK
    SetErrorLevel 1
    Abort
FunctionEnd

Section "Uninstall"
    SetShellVarContext current
    !insertmacro SetupLock
    InitPluginsDir
    SetOutPath "$PLUGINSDIR"
    ClearErrors
    File "${CAIRN_PAYLOAD}\CairnInstallFiles.exe"
    IfErrors unrecognized
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_PATH", w "$INSTDIR")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_EXPECTED_BUILD", w "${CAIRN_BUILD}")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_RESULT", w "$PLUGINSDIR\target.ini")'
    nsExec::ExecToLog '"$PLUGINSDIR\CairnInstallFiles.exe" uninstall'
    Pop $0
    StrCmp $0 32 busy
    StrCmp $0 0 0 unrecognized
    ReadINIStr $Registration "$PLUGINSDIR\target.ini" "Target" "Registration"
    ReadINIStr $ShortcutVersion "$PLUGINSDIR\target.ini" "Target" "ShortcutVersion"
    SetOutPath "$TEMP"
    ClearErrors
    !insertmacro RemovePrograms "$INSTDIR"
    IfErrors busy
    ReadRegStr $0 HKCU "${CAIRN_KEY}" "InstallLocation"
    ${If} $0 == $INSTDIR
        System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_OLD_LINK_VERSION", w "$ShortcutVersion")'
        System::Call 'kernel32::SetEnvironmentVariableW(w "CAIRN_INSTALL_REMOVE_LINKS", w "1")'
        nsExec::ExecToLog '"$PLUGINSDIR\CairnInstallFiles.exe" shortcuts'
        Pop $0
        StrCmp $0 0 0 busy
        DeleteRegKey HKCU "${CAIRN_KEY}"
    ${EndIf}
    !insertmacro RemoveMetadata "$INSTDIR"
    Delete "$INSTDIR\Cairn.build"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    SetErrorLevel 0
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
