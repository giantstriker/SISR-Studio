Unicode true
!include MUI2.nsh
!include x64.nsh
!include WinVer.nsh
!include LogicLib.nsh
Name "SISR Studio"
OutFile "SISR Studio Setup.exe"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\SISR Studio"
SetCompressor /SOLID lzma
SetCompressorDictSize 16
CRCCheck force
!define MUI_ICON "payload\assets\app.ico"
!define MUI_UNICON "payload\assets\app.ico"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\SISRStudio"
!define MUI_WELCOMEPAGE_TITLE "安装 SISR Studio"
!define MUI_WELCOMEPAGE_TEXT "安装到当前用户的本地应用目录。请先退出已安装的 SISR Studio。$\r$\n$\r$\n将自动安装缺少的 USB/IP 和 HidHide 驱动，Windows 可能分别请求管理员权限。已有驱动和手柄访问规则将保留。$\r$\n$\r$\n完整映射需要另行安装并登录 Steam。安装后请在组件管理中配置 Steam 入口。"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TEXT "程序已安装。新装驱动后请重启 Windows。打开 SISR Studio，在组件管理中检查 Steam 入口和布局同步。"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP "需要 Windows 10 或 Windows 11 64 位系统。" /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  SetShellVarContext current
!ifdef QA
  StrCpy $INSTDIR "$EXEDIR\fixture"
!else
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\SISR Studio"
!endif
FunctionEnd

Function un.onInit
  SetRegView 64
  SetShellVarContext current
FunctionEnd

Section
  SetOutPath "$INSTDIR"
  StrCpy $9 ""
  !include "files.nsh"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
!ifndef QA
  CreateShortcut "$DESKTOP\SISR Studio.lnk" "$INSTDIR\SISR Studio.exe"
  CreateShortcut "$SMPROGRAMS\SISR Studio.lnk" "$INSTDIR\SISR Studio.exe"
  WriteRegStr HKCU "${ARP}" "DisplayName" "SISR Studio"
  WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\SISR Studio.exe"
  WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${ARP}" "NoModify" 1
  WriteRegDWORD HKCU "${ARP}" "NoRepair" 1
!endif
  ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\usbip2_ude" "ImagePath"
  ReadRegStr $1 HKLM "SYSTEM\CurrentControlSet\Services\usbip2_filter" "ImagePath"
  ${If} $0 == ""
  ${OrIf} $1 == ""
    DetailPrint "正在安装 USB/IP 虚拟手柄驱动"
!ifndef QA
    ClearErrors
    ExecShellWait "runas" "$INSTDIR\Drivers\USBip-0.9.8.1-x64.exe" "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /RESTARTEXITCODE=3010"
    IfErrors usb_error
    ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\usbip2_ude" "ImagePath"
    ReadRegStr $1 HKLM "SYSTEM\CurrentControlSet\Services\usbip2_filter" "ImagePath"
    StrCmp $0 "" usb_error
    StrCmp $1 "" usb_error usb_done
usb_error:
    StrCpy $9 "$9 USB/IP"
usb_done:
!endif
  ${EndIf}
  ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\HidHide" "ImagePath"
  ReadRegStr $1 HKLM "SYSTEM\CurrentControlSet\Services\GamepadHidHide" "ImagePath"
  ${If} $0 == ""
  ${AndIf} $1 == ""
    DetailPrint "正在安装 HidHide 手柄访问驱动"
!ifndef QA
    ClearErrors
    ExecShellWait "runas" "$INSTDIR\Drivers\HidHide_1.5.230_x64.exe" "/exenoui /qn /norestart"
    IfErrors hid_error
    ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\HidHide" "ImagePath"
    StrCmp $0 "" hid_error hid_done
hid_error:
    StrCpy $9 "$9 HidHide"
hid_done:
!endif
  ${EndIf}
  ${If} $9 != ""
    MessageBox MB_ICONEXCLAMATION "主程序已安装，但未能确认以下驱动已安装：$9。请重启后再次运行安装程序，或从 Drivers 目录手动安装。" /SD IDOK
    SetErrorLevel 2
  ${EndIf}
SectionEnd

Section "Uninstall"
!ifndef QA
  Delete "$DESKTOP\SISR Studio.lnk"
  Delete "$SMPROGRAMS\SISR Studio.lnk"
  DeleteRegKey HKCU "${ARP}"
!endif
  !include "remove.nsh"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
