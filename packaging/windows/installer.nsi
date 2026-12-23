; JVM Desktop（gpui 版）Windows 安装包。
; 安装：JVM Desktop.exe + CLI jvm.exe，默认安装到 %LOCALAPPDATA%\JVM Desktop，
; 安装向导可改为任意可写目录；数据目录由应用按 exe 位置推导为 <安装目录>\workspace。
; 卸载：保留原 Tauri NSIS 钩子的数据清理语义——workspace 除 versions/downloads
; 外全部清理，弹窗询问是否连 JDK 与下载缓存一起删除，并清理本工具写入的环境变量。

!include "MUI2.nsh"

!define PRODUCT_NAME "JVM Desktop"
!define PRODUCT_PUBLISHER "JVM Desktop contributors"
!define PRODUCT_WEB_SITE "https://github.com/geqian618/jvm-desktop"
!define PRODUCT_DIR_REGKEY "Software\${PRODUCT_NAME}"
!define PRODUCT_UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}"
!define APP_EXE_NAME "JVM Desktop.exe"
!define JD_HWND_BROADCAST 0xFFFF
!define JD_WM_SETTINGCHANGE 0x001A

!ifndef PRODUCT_VERSION
  !define PRODUCT_VERSION "0.1.2"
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
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

; 目录选择页校验：当前是免管理员安装（RequestExecutionLevel user），
; 选到 Program Files 等不可写目录时直接禁用「下一步」
Function .onVerifyInstDir
  CreateDirectory $INSTDIR
  ClearErrors
  FileOpen $0 "$INSTDIR\.jvm-install-test.tmp" w
  IfErrors 0 jd_dir_writable
    Abort
  jd_dir_writable:
  FileClose $0
  Delete "$INSTDIR\.jvm-install-test.tmp"
FunctionEnd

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

; 判断 tasklist 输出是否命中目标进程（输出可能带前导换行/空白），结果写入 $2：1=命中
Function un.MatchProcessOutput
  jd_trim_loop:
  StrCpy $3 $1 1
  StrCmp $3 "$\r" jd_trim_char
  StrCmp $3 "$\n" jd_trim_char
  StrCmp $3 " " jd_trim_char
  StrCmp $3 "$\t" jd_trim_char
  Goto jd_trim_done
  jd_trim_char:
  StrCpy $1 $1 "" 1
  Goto jd_trim_loop
  jd_trim_done:
  StrLen $4 "${APP_EXE_NAME}"
  StrCpy $3 $1 $4
  StrCmp $3 "${APP_EXE_NAME}" 0 jd_trim_nomatch
    StrCpy $2 "1"
    Return
  jd_trim_nomatch:
  StrCpy $2 "0"
FunctionEnd

; 卸载前结束仍在运行的应用：exe 被占用时删除会静默失败，
; 直接继续会留下「卸载入口没了、程序还在」的半卸载状态
Function un.KillRunningApp
  nsExec::ExecToStack '"$SYSDIR\tasklist.exe" /FI "IMAGENAME eq ${APP_EXE_NAME}" /NH'
  Pop $0
  Pop $1
  Call un.MatchProcessOutput
  StrCmp $2 "1" jd_app_running jd_app_check_done

  jd_app_running:
  IfSilent jd_app_kill 0
  MessageBox MB_YESNO|MB_ICONEXCLAMATION \
    "${PRODUCT_NAME} 正在运行，需要先退出应用才能卸载。$\n$\n是否结束应用并继续卸载？" \
    IDYES jd_app_kill
  Abort

  jd_app_kill:
  nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /F /IM "${APP_EXE_NAME}"'
  Pop $0
  Pop $1
  Sleep 800
  ; 复核：仍未结束时中止卸载并保留卸载入口，避免半卸载
  nsExec::ExecToStack '"$SYSDIR\tasklist.exe" /FI "IMAGENAME eq ${APP_EXE_NAME}" /NH'
  Pop $0
  Pop $1
  Call un.MatchProcessOutput
  StrCmp $2 "1" 0 jd_app_check_done
    MessageBox MB_OK|MB_ICONSTOP "${PRODUCT_NAME} 无法结束，请手动退出应用后重新卸载。" /SD IDOK
    Abort

  jd_app_check_done:
FunctionEnd

Section "Uninstall"
  SetShellVarContext current

  ; ---- 结束运行中的实例 ----
  Call un.KillRunningApp

  ; ---- 应用文件：删除失败时安排重启后删除 ----
  Delete /REBOOTOK "$INSTDIR\${APP_EXE_NAME}"
  Delete /REBOOTOK "$INSTDIR\jvm.exe"

  ; ---- workspace 清理 ----
  ; 静默卸载（/S）跳过数据目录询问，直接进入环境变量清理（保留数据最安全）
  IfSilent jd_env 0

  ; 只清理应用明确拥有的条目（布局见 jvm-core/src/home.rs 与 window_state.rs）；
  ; workspace 内其它未知文件/目录一律保留，绝不递归删除
  ; current 是 junction：先单独 RMDir 只删链接本身，绝不递归删除目标 JDK
  RMDir "$INSTDIR\workspace\current"
  Delete "$INSTDIR\workspace\default"
  Delete "$INSTDIR\workspace\index.json"
  Delete "$INSTDIR\workspace\projects.json"
  Delete "$INSTDIR\workspace\setting.json"
  Delete "$INSTDIR\workspace\window.json"
  RMDir /r "$INSTDIR\workspace\bin"
  RMDir /r "$INSTDIR\workspace\logs"

  ; ---- 询问是否删除 JDK 安装目录与下载缓存 ----
  MessageBox MB_YESNO|MB_ICONQUESTION \
    "是否同时删除 JDK 安装目录与下载缓存？$\n$\n  $INSTDIR\workspace\versions$\n  $INSTDIR\workspace\downloads$\n$\n选择「否」将保留这两个目录，之后可手动清理。" \
    IDYES jd_del_data IDNO jd_env
jd_del_data:
  RMDir /r "$INSTDIR\workspace\versions"
  RMDir /r "$INSTDIR\workspace\downloads"
  RMDir "$INSTDIR\workspace"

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
  ; NSIS 默认字符串上限为 1024（编译期设定，脚本内无法调大）：长度贴到上限
  ; 时读到的是截断值，此时跳过写回，避免把截断后的 PATH 覆盖回注册表
  StrLen $R6 $R0
  IntCmp $R6 1023 jd_path_too_long jd_path_parse jd_path_too_long
jd_path_too_long:
  DetailPrint "用户 PATH 过长，跳过清理；请手动从 PATH 移除 $INSTDIR\workspace\bin"
  Goto jd_env_done
jd_path_parse:
  StrCpy $R7 $R0       ; 原始值：重建结果与之相同则跳过写回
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
  StrCmp $R2 $R7 jd_env_done 0
  StrCmp $R3 "1" 0 jd_path_del
    WriteRegExpandStr HKCU "Environment" "Path" $R2
    Goto jd_env_done
jd_path_del:
  DeleteRegValue HKCU "Environment" "Path"
jd_env_done:
  ; 异步广播环境变更（不等待各窗口处理，避免无响应窗口拖慢卸载）
  System::Call 'user32::SendNotifyMessageW(p 0xFFFF, i 0x001A, p 0, t "Environment")'

  ; ---- 快捷方式与注册表项最后清理：中途失败时保留卸载入口，可重试 ----
  Delete "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
  RMDir "$SMPROGRAMS\${PRODUCT_NAME}"
  Delete "$DESKTOP\${PRODUCT_NAME}.lnk"
  DeleteRegKey HKCU "${PRODUCT_DIR_REGKEY}"
  DeleteRegKey HKCU "${PRODUCT_UNINST_KEY}"

  ; 卸载器自删与空目录清理（占用时安排重启后删除）
  Delete /REBOOTOK "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR\workspace"
  RMDir "$INSTDIR"
SectionEnd
