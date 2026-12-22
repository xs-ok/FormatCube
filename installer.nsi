; 格式魔方 安装包脚本（NSIS 3 / Unicode）
; 由 scripts/package-windows.ps1 调用：
;   makensis /DAPP_DIR=... /DOUT_FILE=... /DAPP_VER=... installer.nsi
;
; 升级策略：
;   - 默认安装到当前用户目录，不需要管理员权限；
;   - 通过注册表记住上次安装位置，升级时自动定位并覆盖旧版本；
;   - 程序正在运行时询问是否关闭，确认后自动结束进程并继续更新；
;   - 首页可选择创建桌面快捷方式，默认不勾选。

Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "nsDialogs.nsh"
!include "StrFunc.nsh"

${StrStr}
${UnStrStr}

!ifndef APP_DIR
  !define APP_DIR "dist\portable"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "FormatCube-setup.exe"
!endif
!ifndef APP_VER
  !define APP_VER "0.0.0"
!endif

!define APP_NAME "格式魔方"
!define APP_EXE "FormatCube.exe"
!define APP_KEY "Software\FormatCube"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\FormatCube"

Name "${APP_NAME}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\FormatCube"
InstallDirRegKey HKCU "${APP_KEY}" "InstallDir"
RequestExecutionLevel user
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
ManifestSupportedOS all
SetCompressor /SOLID lzma
SetCompressorDictSize 64
CRCCheck on
XPStyle on

!define MUI_ICON "assets\icon.ico"
!define MUI_UNICON "assets\icon.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "立即运行 ${APP_NAME}"

Var PREV_DIR
Var PREV_VER
Var DesktopShortcut
Var DesktopChk
Var UnKeepConfig
Var UnKeepConfigChk

Page custom WelcomePageCreate WelcomePageLeave
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
UninstPage custom un.ConfigPageCreate un.ConfigPageLeave
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"

Function WelcomePageCreate
  !insertmacro MUI_HEADER_TEXT "欢迎使用 ${APP_NAME}" "安装前请确认以下选项，然后点击“下一步”。"
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}

  ${NSD_CreateLabel} 0 0 100% 46u "即将安装 ${APP_NAME} ${APP_VER}。$\r$\n$\r$\n安装范围：当前用户，无需管理员权限。$\r$\n如果之前安装过，会自动定位原安装位置并覆盖更新；手动指定的程序路径会保留。"
  Pop $1

  ${NSD_CreateCheckbox} 0 58u 100% 12u "创建桌面快捷方式"
  Pop $DesktopChk
  IfFileExists "$DESKTOP\${APP_NAME}.lnk" 0 +2
    ${NSD_Check} $DesktopChk

  nsDialogs::Show
FunctionEnd

Function WelcomePageLeave
  ${NSD_GetState} $DesktopChk $DesktopShortcut
FunctionEnd

Function .onInit
  StrCpy $DesktopShortcut ${BST_UNCHECKED}

  ReadRegStr $PREV_DIR HKCU "${APP_KEY}" "InstallDir"
  ReadRegStr $PREV_VER HKCU "${UNINST_KEY}" "DisplayVersion"

  ${IfNot} ${Silent}
    ${If} $PREV_VER != ""
      MessageBox MB_OK|MB_ICONINFORMATION "检测到已安装版本 $PREV_VER。$\r$\n将更新到 ${APP_VER}，并安装到原目录。$\r$\n手动指定的程序路径会保留。"
    ${EndIf}
  ${EndIf}

  ; 程序正在运行：询问是否自动关闭（静默安装直接关闭）
  nsExec::ExecToStack 'tasklist /FI "IMAGENAME eq ${APP_EXE}" /NH'
  Pop $2
  Pop $3
  ${StrStr} $4 $3 ".exe"
  ${If} $4 != ""
    IfSilent 0 ask_close
      nsExec::Exec 'taskkill /F /IM "${APP_EXE}"'
      Pop $5
      Sleep 2000
      Goto close_done
    ask_close:
      MessageBox MB_YESNO|MB_ICONQUESTION "${APP_NAME} 正在运行。$\r$\n是否关闭它并继续更新？$\r$\n（选“否”将退出安装）" IDYES +2
      Abort
      nsExec::Exec 'taskkill /F /IM "${APP_EXE}"'
      Pop $5
      Sleep 2000
    close_done:
  ${EndIf}
FunctionEnd

Section "主程序（必需）" SEC_MAIN
  SectionIn RO

  ; 用户手动指定的程序路径在 %APPDATA%\FormatCube\tools.ini，不在安装目录内；
  ; 更新到原安装目录时只清理旧版本文件，不会影响这些设置。
  StrCmp $INSTDIR $PREV_DIR 0 no_cleanup
  StrCmp $PREV_DIR "" no_cleanup
    RMDir /r "$INSTDIR"
  no_cleanup:

  SetOutPath "$INSTDIR"
  File "${APP_DIR}\${APP_EXE}"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\卸载 ${APP_NAME}.lnk" "$INSTDIR\uninstall.exe"

  ${If} $DesktopShortcut == ${BST_CHECKED}
    CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}"
  ${Else}
    Delete "$DESKTOP\${APP_NAME}.lnk"
  ${EndIf}

  WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${APP_VER}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "FormatCube"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
SectionEnd

Function un.onInit
  StrCpy $UnKeepConfig ${BST_CHECKED}
  nsExec::ExecToStack 'tasklist /FI "IMAGENAME eq ${APP_EXE}" /NH'
  Pop $2
  Pop $3
  ${UnStrStr} $4 $3 ".exe"
  ${If} $4 != ""
    IfSilent 0 ask_close
      nsExec::Exec 'taskkill /F /IM "${APP_EXE}"'
      Pop $5
      Sleep 2000
      Goto close_done
    ask_close:
      MessageBox MB_YESNO|MB_ICONQUESTION "${APP_NAME} 正在运行。$\r$\n是否关闭它并继续卸载？$\r$\n（选“否”将退出卸载）" IDYES +2
      Abort
      nsExec::Exec 'taskkill /F /IM "${APP_EXE}"'
      Pop $5
      Sleep 2000
    close_done:
  ${EndIf}
FunctionEnd

Function un.ConfigPageCreate
  !insertmacro MUI_HEADER_TEXT "卸载 ${APP_NAME}" "请选择是否保留手动指定的外部程序路径。"
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}

  ${NSD_CreateLabel} 0 0 100% 28u "卸载会移除程序、快捷方式和卸载信息。"
  Pop $1
  ${NSD_CreateCheckbox} 0 34u 100% 14u "保留配置文件（手动指定的程序路径，推荐）"
  Pop $UnKeepConfigChk
  ${If} $UnKeepConfig == ${BST_CHECKED}
    ${NSD_Check} $UnKeepConfigChk
  ${EndIf}

  nsDialogs::Show
FunctionEnd

Function un.ConfigPageLeave
  ${NSD_GetState} $UnKeepConfigChk $UnKeepConfig
FunctionEnd

Section "Uninstall"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  RMDir /r "$SMPROGRAMS\${APP_NAME}"

  ; 安全校验：拒绝删除盘符根目录或系统目录，其余整目录删除。
  ${If} $INSTDIR != ""
  ${AndIf} $INSTDIR != "C:\"
  ${AndIf} $INSTDIR != "C:\Windows"
    RMDir /r "$INSTDIR"
  ${EndIf}

  ; 默认保留 %APPDATA%\FormatCube\tools.ini；只有用户取消勾选时才移除。
  ${If} $UnKeepConfig != ${BST_CHECKED}
    Delete "$APPDATA\FormatCube\tools.ini"
    RMDir "$APPDATA\FormatCube"
  ${EndIf}

  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"
SectionEnd
