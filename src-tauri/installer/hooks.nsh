; Lo que ForJalAI cambia del instalador de Tauri: los textos de bienvenida y despedida, que al
; actualizar no proponga desinstalar antes, cómo se pone WebView2 y qué se borra al desinstalar.
; Los textos están en Spanish.nsh y English.nsh.

; ---------------------------------------------------------------------------
; Textos
; ---------------------------------------------------------------------------

!define MUI_WELCOMEPAGE_TITLE "$(forjalWelcomeTitle)"
!define MUI_WELCOMEPAGE_TEXT "$(forjalWelcomeText)"
!define MUI_DIRECTORYPAGE_TEXT_TOP "$(forjalFolderText)"
!define MUI_FINISHPAGE_TITLE "$(forjalFinishTitle)"
!define MUI_FINISHPAGE_TEXT "$(forjalFinishText)"
!define MUI_FINISHPAGE_RUN_TEXT "$(forjalFinishRun)"
!define MUI_UNCONFIRMPAGE_TEXT_TOP "$(forjalUninstallText)"
!define MUI_HEADERIMAGE_RIGHT

; ---------------------------------------------------------------------------
; Actualizar
; ---------------------------------------------------------------------------

; De fábrica viene marcado «desinstalar antes de instalar», y por ese camino vuelve a salir la
; casilla de borrar los datos. Para actualizar basta con ponerlo encima.
!define MUI_CUSTOMFUNCTION_GUIINIT ForjalUpgradeInPlace

; Aquí, y no arriba, porque `$ReinstallPageCheck` se declara justo antes.
!macro NSIS_HOOK_PREFINISHPAGE
  ; Al acabar de copiar pasa solo a la última pantalla. Si algo falla, NSIS se queda en esta.
  !undef MUI_FINISHPAGE_NOAUTOCLOSE

  Function ForjalUpgradeInPlace
    Push $0
    Push $1
    ReadRegStr $0 SHCTX "${UNINSTKEY}" "DisplayVersion"
    ${If} $0 != ""
      nsis_tauri_utils::SemverCompare "${VERSION}" $0
      Pop $1
      ${If} $1 = 1
        StrCpy $ReinstallPageCheck 2
      ${EndIf}
    ${EndIf}
    Pop $1
    Pop $0
  FunctionEnd
!macroend

; ---------------------------------------------------------------------------
; WebView2
; ---------------------------------------------------------------------------

; Con ella dibuja ForJalAI su ventana. Viene con Windows 11, pero puede faltar. La pone este guion y no
; el de Tauri (`webviewInstallMode`: `skip`), que deja la barra quieta sin decir por qué, corta el
; aviso si algo falla, y en el Espacio aislado de Windows se rinde: allí está, pero sin apuntar en el
; registro, y no deja instalarla otra vez. Con que esté basta: ForJalAI la encuentra
; (`src/webview_folder.rs`).

!define FORJAL_WEBVIEW "Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define FORJAL_WEBVIEW_SETUP "$TEMP\MicrosoftEdgeWebview2Setup.exe"
!define PBS_MARQUEE 0x08

; En $0, la versión que hay. Vacío si no hay ninguna: de una que se quitó queda apuntado «0.0.0.0».
Function ForjalFindWebview
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\${FORJAL_WEBVIEW}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "SOFTWARE\${FORJAL_WEBVIEW}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    StrCpy $0 ""
    FindFirst $1 $2 "$PROGRAMFILES32\Microsoft\EdgeWebView\Application\*.*"
    ${DoUntil} $2 == ""
      ${If} ${FileExists} "$PROGRAMFILES32\Microsoft\EdgeWebView\Application\$2\EBWebView\x64\EmbeddedBrowserWebView.dll"
        StrCpy $0 $2
      ${EndIf}
      FindNext $1 $2
    ${Loop}
    FindClose $1
  ${EndIf}
FunctionEnd

; La descarga y la pone con el programa de Microsoft. En $3, qué ha contestado.
Function ForjalGetWebview
  DetailPrint "$(forjalWebviewWorking)"
  ; Lo que cuentan las órdenes de abajo taparía esa frase. Y no se sabe cuánto falta: la barra se
  ; mueve, para que no parezca parada.
  SetDetailsPrint none
  ${IfNot} ${Silent}
    FindWindow $1 "#32770" "" $HWNDPARENT
    GetDlgItem $1 $1 1004
    System::Call "user32::GetWindowLong(p r1, i -16) i .r2"
    IntOp $4 $2 | ${PBS_MARQUEE}
    System::Call "user32::SetWindowLong(p r1, i -16, i r4)"
    SendMessage $1 ${PBM_SETMARQUEE} 1 30
  ${EndIf}

  Delete "${FORJAL_WEBVIEW_SETUP}"
  NSISdl::download_quiet "https://go.microsoft.com/fwlink/p/?LinkId=2124703" "${FORJAL_WEBVIEW_SETUP}"
  Pop $3
  ${If} $3 == "success"
    ExecWait '"${FORJAL_WEBVIEW_SETUP}" /silent /install' $3
  ${EndIf}
  Delete "${FORJAL_WEBVIEW_SETUP}"

  ${IfNot} ${Silent}
    SendMessage $1 ${PBM_SETMARQUEE} 0 0
    System::Call "user32::SetWindowLong(p r1, i -16, i r2)"
  ${EndIf}
  SetDetailsPrint both
  ClearErrors
FunctionEnd

!macro NSIS_HOOK_PREINSTALL
  ; Al actualizar ya estaba.
  ${If} $UpdateMode <> 1
    Call ForjalFindWebview
    ${DoWhile} $0 == ""
      Call ForjalGetWebview
      Call ForjalFindWebview
      ${If} $0 == ""
      ${AndIf} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(forjalWebviewFailed)" /SD IDCANCEL IDCANCEL`
        ; Aún no se ha copiado nada: fuera también la carpeta.
        SetOutPath $TEMP
        RMDir "$INSTDIR"
        Abort "$(forjalWebviewMissing)"
      ${EndIf}
    ${Loop}
  ${EndIf}
!macroend

; ---------------------------------------------------------------------------
; Idioma del desinstalador
; ---------------------------------------------------------------------------

; Tauri guarda el idioma al pasar por las pantallas. Instalado en silencio no pasa por ninguna, y el
; desinstalador saldría en inglés.
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "${MANUPRODUCTKEY}" "Installer Language" $LANGUAGE
!macroend

; ---------------------------------------------------------------------------
; Desinstalar
; ---------------------------------------------------------------------------

; `conversaciones` si se marcó la casilla, y `modelos` si se dijo que sí: lo que se le pide a
; ForJalAI que borre (`src/uninstall.rs`).
Var ForjalForget
Var ForjalMegabytes

; Suma a $ForjalMegabytes lo que ocupa una carpeta de ForJalAI.
!macro ForjalAddSize FOLDER
  ${If} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\${FOLDER}\*.*"
    ${GetSize} "$LOCALAPPDATA\${BUNDLEID}\${FOLDER}" "/S=0M" $0 $1 $2
    IntOp $ForjalMegabytes $ForjalMegabytes + $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Al actualizar no se borra nada.
  ${If} $UpdateMode <> 1
    ; Los datos se los lleva ForJalAI, así que tiene que estar cerrado ya.
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"

    StrCpy $ForjalForget ""
    ${If} $DeleteAppDataCheckboxState = 1
      StrCpy $ForjalForget " conversaciones"
    ${EndIf}
    ; La plantilla borraría con ella también los modelos.
    StrCpy $ForjalMegabytes $DeleteAppDataCheckboxState
    StrCpy $DeleteAppDataCheckboxState 0

    ${If} ${Silent}
    ${OrIf} $PassiveMode = 1
      ; Sin nadie delante no se pregunta: `/DELETEAPPDATA` quiere decir todo.
      ${If} $ForjalMegabytes = 1
        StrCpy $ForjalForget " conversaciones modelos"
      ${EndIf}
    ${Else}
      StrCpy $ForjalMegabytes 0
      !insertmacro ForjalAddSize "engines"
      !insertmacro ForjalAddSize "models"
      ${If} $ForjalMegabytes > 0
        ; En GB, con un decimal y redondeando.
        IntOp $0 $ForjalMegabytes * 10
        IntOp $0 $0 + 512
        IntOp $0 $0 / 1024
        IntOp $1 $0 % 10
        IntOp $0 $0 / 10
        MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "$(forjalAskModels)" IDNO forjal_keep_models
          StrCpy $ForjalForget "$ForjalForget modelos"
        forjal_keep_models:
      ${EndIf}
    ${EndIf}

    ${If} $ForjalForget != ""
      DetailPrint "$(forjalForgetting)"
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --borrar-datos$ForjalForget' $0
      ${If} ${Errors}
      ${OrIf} $0 <> 0
        DetailPrint "$(forjalForgetFailed)"
        MessageBox MB_OK|MB_ICONEXCLAMATION "$(forjalForgetFailed)" /SD IDOK
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ; Dónde estaba instalado y en qué idioma: sin ForJalAI, no sirve de nada.
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"
  ${EndIf}
!macroend
