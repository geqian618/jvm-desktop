; JVM Desktop（gpui 版）Windows 安装包。
; 安装：JVM Desktop.exe + CLI jvm.exe 到 %LOCALAPPDATA%\JVM Desktop，
; 数据目录由应用按 exe 位置推导为 <安装目录>\workspace。
; 卸载：保留原 Tauri NSIS 钩子的数据清理语义——workspace 除 versions/downloads
; 外全部清理，弹窗询问是否连 JDK 与下载缓存一起删除，并清理本工具写入的环境变量。

!include "MUI2.nsh"

!define PRODUCT_NAME "JVM Desktop"
!define PRODUCT_PUBLISHER "JVM Desktop contributors"
!define PRODUCT_WEB_SITE "https://github.com/geqian618/jvm-desktop"
!define PRODUCT_DIR_REGKEY "Software\${PRODUCT_NAME}"
!define PRODUCT_UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}"
!define JD_HWND_BROADCAST 0xFFFF
!define JD_WM_SETTINGCHANGE 0x001A

!ifndef PRODUCT_VERSION
  !define PRODUCT_VERSION "0.1.1"
!endif
!ifndef SOURCE_DIR
  !define SOURCE_DIR "stage"
!endif
!ifndef OUTPUT_FILE
  !define OUTPUT_FILE "JVM Desktop_${PRODUCT_VERSION}_x64-setup.exe"
!endif

Name "${PRODUCT_NAME} ${PRODUCT_VERSION}"
OutFile "${OUTPUT_FILE}"
InstallDir "$LOCALAPPDATA\${PRODUCT_NAME}"
InstallDirRegKey HKCU "${PRODUCT_DIR_REGKEY}" "InstallDir"
RequestExecutionLevel user
Unicode true
SetCompressor /SOLID lzma
BrandingText "${PRODUCT_NAME}"

VIProductVersion "${PRODUCT_VERSION}.0"
VIAddVersionKey "ProductName" "${PRODUCT_NAME}"
VIAddVersionKey "ProductVersion" "${PRODUCT_VERSION}"
VIAddVersionKey "FileVersion" "${PRODUCT_VERSION}.0"
VIAddVersionKey "CompanyName" "${PRODUCT_PUBLISHER}"
VIAddVersionKey "LegalCopyright" "MIT"

!define MUI_ICON "${SOURCE_DIR}\icon.ico"
!define MUI_UNICON "${SOURCE_DIR}\icon.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\JVM Desktop.exe"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Section "Install"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "${SOURCE_DIR}\JVM Desktop.exe"
  File "${SOURCE_DIR}\jvm.exe"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\${PRODUCT_NAME}"
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk" "$INSTDIR\JVM Desktop.exe"
  CreateShortCut "$DESKTOP\${PRODUCT_NAME}.lnk" "$INSTDIR\JVM Desktop.exe"

  WriteRegStr HKCU "${PRODUCT_DIR_REGKEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "DisplayVersion" "${PRODUCT_VERSION}"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "Publisher" "${PRODUCT_PUBLISHER}"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "URLInfoAbout" "${PRODUCT_WEB_SITE}"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "DisplayIcon" "$INSTDIR\JVM Desktop.exe,0"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${PRODUCT_UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${PRODUCT_UNINST_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current

  ; ---- 应用本体与快捷方式 ----
  Delete "$INSTDIR\JVM Desktop.exe"
  Delete "$INSTDIR\jvm.exe"
  Delete "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
  RMDir "$SMPROGRAMS\${PRODUCT_NAME}"
  Delete "$DESKTOP\${PRODUCT_NAME}.lnk"
  DeleteRegKey HKCU "${PRODUCT_DIR_REGKEY}"
  DeleteRegKey HKCU "${PRODUCT_UNINST_KEY}"

  ; ---- workspace 清理 ----
  ; 静默卸载（/S）直接跳过：不能被 MessageBox 卡住，且保留数据最安全
  IfSilent jd_done 0

  ; current 是 junction：先单独 RMDir 只删链接本身，绝不递归删除目标 JDK
  RMDir "$INSTDIR\workspace\current"
  ClearErrors
  FindFirst $R5 $R6 "$INSTDIR\workspace\*.*"
jd_ws_loop:
  StrCmp $R6 "" jd_ws_done 0
  StrCmp $R6 "." jd_ws_next 0
  StrCmp $R6 ".." jd_ws_next 0
  StrCmp $R6 "versions" jd_ws_next 0
  StrCmp $R6 "downloads" jd_ws_next 0
  StrCmp $R6 "current" jd_ws_next 0
  IfFileExists "$INSTDIR\workspace\$R6\*.*" 0 jd_ws_file
    RMDir /r "$INSTDIR\workspace\$R6"
    Goto jd_ws_next
jd_ws_file:
  Delete "$INSTDIR\workspace\$R6"
jd_ws_next:
  ClearErrors
  FindNext $R5 $R6
  IfErrors jd_ws_done jd_ws_loop
jd_ws_done:
  FindClose $R5

  ; ---- 询问是否删除 JDK 安装目录与下载缓存 ----
  MessageBox MB_YESNO|MB_ICONQUESTION \
    "是否同时删除 JDK 安装目录与下载缓存？$\n$\n  $INSTDIR\workspace\versions$\n  $INSTDIR\workspace\downloads$\n$\n选择「否」将保留这两个目录，之后可手动清理。" \
    IDYES jd_del_data IDNO jd_env
jd_del_data:
  RMDir /r "$INSTDIR\workspace\versions"
  RMDir /r "$INSTDIR\workspace\downloads"
  RMDir "$INSTDIR\workspace"
  RMDir "$INSTDIR"

  ; ---- 清理本工具写入的用户环境变量 ----
  ; NSIS 的 StrCmp 默认大小写不敏感，适合路径比较
jd_env:
  ReadRegStr $R0 HKCU "Environment" "JVM_HOME"
  StrCmp $R0 "$INSTDIR\workspace" 0 jd_env_2
    DeleteRegValue HKCU "Environment" "JVM_HOME"
jd_env_2:
  ReadRegStr $R0 HKCU "Environment" "JAVA_HOME"
  StrCmp $R0 "$INSTDIR\workspace\current" 0 jd_env_3
    DeleteRegValue HKCU "Environment" "JAVA_HOME"
jd_env_3:
  ; PATH：逐段扫描重建，移除 "$INSTDIR\workspace\bin" 条目，其余原样保留
  ReadRegStr $R0 HKCU "Environment" "Path"
  StrCpy $R1 "$INSTDIR\workspace\bin"
  StrCpy $R2 ""        ; 重建结果
  StrCpy $R3 "0"       ; 是否已写入过条目
jd_path_scan:
  StrCmp $R0 "" jd_path_write 0
  StrCpy $R4 ""        ; 当前段
jd_path_chop:
  StrCmp $R0 "" jd_path_emit 0
  StrCpy $R5 $R0 1
  StrCmp $R5 ";" jd_path_consume 0
  StrCpy $R4 "$R4$R5"
  StrCpy $R0 $R0 "" 1
  Goto jd_path_chop
jd_path_consume:
  StrCpy $R0 $R0 "" 1
jd_path_emit:
  StrCmp $R4 "" jd_path_scan 0
  StrCmp $R4 $R1 jd_path_scan 0
  StrCmp $R3 "1" jd_path_semi 0
    StrCpy $R2 "$R4"
    StrCpy $R3 "1"
    Goto jd_path_scan
jd_path_semi:
  StrCpy $R2 "$R2;$R4"
  Goto jd_path_scan
jd_path_write:
  StrCmp $R3 "1" 0 jd_path_del
    WriteRegExpandStr HKCU "Environment" "Path" $R2
    Goto jd_env_done
jd_path_del:
  DeleteRegValue HKCU "Environment" "Path"
jd_env_done:
  SendMessage ${JD_HWND_BROADCAST} ${JD_WM_SETTINGCHANGE} 0 "STR:Environment"

jd_done:
  Delete "$INSTDIR\uninstall.exe"
  ; 数据被保留时（选了「否」或静默）这里只会删掉已经空了的目录
  RMDir "$INSTDIR\workspace"
  RMDir "$INSTDIR"
SectionEnd
