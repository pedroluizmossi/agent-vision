; A tela única do instalador do Windows (ADR 0122).
;
; O Tauri inclui este arquivo no `installer.nsi` dele logo depois do MUI2 e antes das páginas. Em vez de guardar uma cópia do modelo,
; trocamos as macros do MUI2 que ele insere para desenhar cada página. Copiar arquivos, registro, atalhos, atualização e desinstalação
; continuam sendo os do Tauri.
;
; | No modelo                 | Aqui                                                        |
; |---------------------------|-------------------------------------------------------------|
; | `MUI_PAGE_WELCOME`        | `AvInicio`: o botão e as opções                             |
; | `PageReinstall`           | passa direto: `AvInicio` já disse o que está instalado      |
; | `MUI_PAGE_DIRECTORY`      | `AvRetoma`: devolve os modos que a página acima leu         |
; | `MUI_PAGE_INSTFILES`      | a do MUI2, com a barra redesenhada por `AvCopia`            |
; | `MUI_PAGE_FINISH`         | `AvFim`: cria o atalho, abre o app e fecha                  |
;
; Se o modelo mudar, a compilação para: nas conferências de `NSIS_HOOK_POSTINSTALL`, numa função que sumiu ou numa variável que não
; existe mais (aviso 6000, que aqui é erro). `scripts/windows-installer-e2e.py` percorre a janela.
;
; Este arquivo precisa do BOM: sem ele, o makensis lê os acentos errado.

!pragma warning error 6000

!include nsDialogs.nsh
!include LogicLib.nsh
!include "${__FILEDIR__}\path.nsh"

; Cores em RRGGBB; as `_BGR` são as mesmas no formato do Windows.
; Guardada já: dentro de uma macro, `__FILEDIR__` seria a pasta do `installer.nsi`.
!define AV_ARTES "${__FILEDIR__}"
!define AV_FUNDO 171D38
!define AV_FUNDO_BGR 0x381D17
!define AV_CAMPO 2A3463
!define AV_CAMPO_BGR 0x63342A
!define AV_BOTAO 5563E0
!define AV_BARRA_BGR 0xFF9284
!define AV_TEXTO FFFFFF
!define AV_APOIO C5CDF5
!define AV_DISCRETO 98A3DA

SetFont "Segoe UI" 9
ShowInstDetails nevershow
!define MUI_CUSTOMFUNCTION_GUIINIT AvJanela

Var AvDpi
Var AvCoruja
Var AvFundoDoBotao
Var AvCampo
Var AvMudar
Var AvCaixa
Var AvRotulo
Var AvRodape
Var AvOpcoesAbertas
Var AvPasta
Var AvAtalho
Var AvInstalada   ; versão já instalada, vazia se não houver
Var AvPassivo     ; `$PassiveMode` e `$UpdateMode` de quem chamou, guardados enquanto `PageReinstall` passa
Var AvAtualizando

; ---- As páginas ------------------------------------------------------------------------------------------------------------------

!macroundef MUI_PAGE_WELCOME
!macro MUI_PAGE_WELCOME
  !define AV_TROCOU_INICIO
  !insertmacro MUI_UNSET MUI_PAGE_CUSTOMFUNCTION_PRE
  Page custom AvInicio AvInicioSai
!macroend

!macroundef MUI_PAGE_DIRECTORY
!macro MUI_PAGE_DIRECTORY
  !define AV_TROCOU_PASTA
  !insertmacro MUI_UNSET MUI_PAGE_CUSTOMFUNCTION_PRE
  Page custom AvRetoma
!macroend

!macroundef MUI_PAGE_INSTFILES
!macro MUI_PAGE_INSTFILES
  !define AV_TROCOU_COPIA
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW AvCopia
  !insertmacro MUI_PAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_INSTFILES
!macroend

; As funções ficam aqui, e não no alto do arquivo, porque só neste ponto do modelo as variáveis dele já existem.
!macroundef MUI_PAGE_FINISH
!macro MUI_PAGE_FINISH
  !define AV_TROCOU_FIM
  !insertmacro MUI_UNSET MUI_PAGE_CUSTOMFUNCTION_PRE
  AutoCloseWindow true
  Page custom AvFim
  !insertmacro AV_FUNCOES
!macroend

; Inserida logo depois dos idiomas, que as `LangString` precisam achar carregados.
!macroundef MUI_RESERVEFILE_LANGDLL
!macro MUI_RESERVEFILE_LANGDLL
  !define AV_TROCOU_TEXTOS
  !insertmacro AV_TEXTOS
!macroend

; ---- Textos ----------------------------------------------------------------------------------------------------------------------

!macro AV_TEXTO NOME PT EN
  LangString ${NOME} ${LANG_PORTUGUESEBR} "${PT}"
  LangString ${NOME} ${LANG_ENGLISH} "${EN}"
!macroend

!macro AV_TEXTOS
  !insertmacro AV_TEXTO avFrase "Claude Code, Codex, Oh My Pi e Antigravity num painel só." "Claude Code, Codex, Oh My Pi and Antigravity in one place."
  !insertmacro AV_TEXTO avInstalar "Instalar" "Install"
  !insertmacro AV_TEXTO avAtualizar "Atualizar" "Update"
  !insertmacro AV_TEXTO avReinstalar "Reinstalar" "Reinstall"
  !insertmacro AV_TEXTO avVoltar "Instalar a ${VERSION}" "Install ${VERSION}"
  !insertmacro AV_TEXTO avOpcoes "Opções" "Options"
  !insertmacro AV_TEXTO avMudar "Mudar" "Change"
  !insertmacro AV_TEXTO avEscolha "Onde instalar o ${PRODUCTNAME}" "Where to install ${PRODUCTNAME}"
  !insertmacro AV_TEXTO avAtalho "Criar atalho na área de trabalho" "Create a desktop shortcut"
  !insertmacro AV_TEXTO avRodape "Versão ${VERSION}. Não pede senha de administrador." "Version ${VERSION}. No administrator password needed."
  !insertmacro AV_TEXTO avRodapeJaTem "Instalada: $AvInstalada. Nova: ${VERSION}. Seus dados ficam." "Installed: $AvInstalada. New: ${VERSION}. Your data stays."
  !insertmacro AV_TEXTO avRodapeIgual "A ${VERSION} já está instalada. Seus dados ficam." "${VERSION} is already installed. Your data stays."
  !insertmacro AV_TEXTO avRodapeNova "Você tem a $AvInstalada, mais nova que esta." "You have $AvInstalada, which is newer than this one."
  !insertmacro AV_TEXTO avSemPasta "Não dá para gravar nesta pasta. Escolha outra." "This folder is not writable. Choose another one."
  !insertmacro AV_TEXTO avCopiando "Copiando os arquivos..." "Copying files..."
  !insertmacro AV_TEXTO avFecheApp "Feche o ${PRODUCTNAME} para continuar." "Close ${PRODUCTNAME} to continue."
  !insertmacro AV_TEXTO avPronto "Tudo pronto" "All set"
  !insertmacro AV_TEXTO avAbrindo "Abrindo o ${PRODUCTNAME}..." "Opening ${PRODUCTNAME}..."
!macroend

; ---- Apoio -----------------------------------------------------------------------------------------------------------------------

; As medidas são em pixels de uma tela a 100%. `AV_PX` as leva para o zoom do Windows.
!macro AV_PX SAIDA VALOR
  IntOp ${SAIDA} ${VALOR} * $AvDpi
  IntOp ${SAIDA} ${SAIDA} / 96
!macroend

; Põe em $R1 a $R4 o retângulo na escala da tela.
!macro AV_AREA X Y L A
  !insertmacro AV_PX $R1 ${X}
  !insertmacro AV_PX $R2 ${Y}
  !insertmacro AV_PX $R3 ${L}
  !insertmacro AV_PX $R4 ${A}
!macroend

!macro AV_MOVE JANELA X Y L A
  !insertmacro AV_AREA ${X} ${Y} ${L} ${A}
  System::Call 'user32::SetWindowPos(p ${JANELA}, p 0, i R1, i R2, i R3, i R4, i 0x24)' ; SWP_NOZORDER | SWP_FRAMECHANGED
!macroend

; Um texto ou imagem. Posto na janela, e não na página, ele não pisca na troca de página.
!macro AV_FIXO SAIDA DONA ESTILO TEXTO X Y L A
  !insertmacro AV_AREA ${X} ${Y} ${L} ${A}
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "${TEXTO}", i ${ESTILO}, i R1, i R2, i R3, i R4, p ${DONA}, p 0, p 0, p 0) p .s'
  Pop ${SAIDA}
!macroend

; Lê um PNG (feito a 200%) no tamanho pedido: o `LoadImage` do NSIS só lê BMP e reduz mal.
!macro AV_IMAGEM SAIDA ARQUIVO L A
  !insertmacro AV_AREA 0 0 ${L} ${A}
  System::Call 'gdiplus::GdipCreateBitmapFromFile(w "$PLUGINSDIR\${ARQUIVO}", *p .r1)'
  System::Call 'gdiplus::GdipGetImageThumbnail(p r1, i R3, i R4, *p .r2, p 0, p 0)'
  System::Call 'gdiplus::GdipCreateHBITMAPFromBitmap(p r2, *p .s, i 0xFF${AV_FUNDO})'
  Pop ${SAIDA}
  System::Call 'gdiplus::GdipDisposeImage(p r2)'
  System::Call 'gdiplus::GdipDisposeImage(p r1)'
!macroend

!macro AV_PAGINA
  nsDialogs::Create 1018
  Pop $0
  SetCtlColors $0 ${AV_TEXTO} ${AV_FUNDO}
!macroend

!macro AV_CONTROLE SAIDA TIPO TEXTO X Y L A COR FUNDO
  !insertmacro AV_AREA ${X} ${Y} ${L} ${A}
  ${NSD_Create${TIPO}} $R1 $R2 $R3 $R4 "${TEXTO}"
  Pop ${SAIDA}
  SetCtlColors ${SAIDA} ${COR} ${FUNDO}
!macroend

; ---- Funções ---------------------------------------------------------------------------------------------------------------------

!macro AV_FUNCOES

; A janela: esconde a moldura do assistente e desenha o que fica em todas as páginas.
Function AvJanela
  System::Call 'user32::GetDpiForSystem() i .s'
  Pop $AvDpi
  ${IfThen} $AvDpi < 96 ${|} StrCpy $AvDpi 96 ${|}

  SetCtlColors $HWNDPARENT ${AV_TEXTO} ${AV_FUNDO}
  ; Barra de título escura e, no Windows 11, da cor do fundo.
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 1, i 4)'
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 35, *i ${AV_FUNDO_BGR}, i 4)'

  ; Área útil de 680 x 420, no meio da área de trabalho.
  !insertmacro AV_AREA 0 0 680 420
  System::Call '*(i 0, i 0, i R3, i R4) p .r9'
  System::Call 'user32::GetWindowLong(p $HWNDPARENT, i -16) i .r8'
  System::Call 'user32::AdjustWindowRect(p r9, i r8, i 0)'
  System::Call '*$9(i .r1, i .r2, i .r3, i .r4)'
  IntOp $R3 $3 - $1
  IntOp $R4 $4 - $2
  System::Call 'user32::SystemParametersInfo(i 0x30, i 0, p r9, i 0)'
  System::Call '*$9(i .r1, i .r2, i .r3, i .r4)'
  System::Free $9
  IntOp $R1 $1 + $3
  IntOp $R1 $R1 - $R3
  IntOp $R1 $R1 / 2
  IntOp $R2 $2 + $4
  IntOp $R2 $R2 - $R4
  IntOp $R2 $R2 / 2
  System::Call 'user32::SetWindowPos(p $HWNDPARENT, p 0, i R1, i R2, i R3, i R4, i 4)'

  ${For} $1 1028 1046
    GetDlgItem $0 $HWNDPARENT $1
    ${IfThen} $0 <> 0 ${|} ShowWindow $0 ${SW_HIDE} ${|}
  ${Next}
  GetDlgItem $0 $HWNDPARENT 1256
  ShowWindow $0 ${SW_HIDE}
  ; Os riscos do assistente não têm id próprio (-1).
  ${Do}
    GetDlgItem $0 $HWNDPARENT 65535
    ${IfThen} $0 = 0 ${|} ${Break} ${|}
    System::Call 'user32::DestroyWindow(p r0)'
  ${Loop}

  ; Os botões do assistente saem da vista. "Próximo" segue valendo para o Enter e para os nossos botões.
  ${For} $1 1 3
    GetDlgItem $0 $HWNDPARENT $1
    !insertmacro AV_MOVE $0 -900 0 80 24
  ${Next}
  GetDlgItem $0 $HWNDPARENT 1018
  !insertmacro AV_MOVE $0 40 168 320 232

  CreateFont $1 "Segoe UI Semibold" 23 600
  CreateFont $2 "Segoe UI" 11 400
  !insertmacro AV_FIXO $0 $HWNDPARENT 0x50000080 "${PRODUCTNAME}" 38 44 320 46
  SetCtlColors $0 ${AV_TEXTO} ${AV_FUNDO}
  SendMessage $0 ${WM_SETFONT} $1 1
  !insertmacro AV_FIXO $0 $HWNDPARENT 0x50000080 "$(avFrase)" 40 96 300 46
  SetCtlColors $0 ${AV_APOIO} ${AV_FUNDO}
  SendMessage $0 ${WM_SETFONT} $2 1

  InitPluginsDir
  File "/oname=$PLUGINSDIR\coruja.png" "${AV_ARTES}\coruja.png"
  File "/oname=$PLUGINSDIR\botao.png" "${AV_ARTES}\botao.png"
  System::Call '*(i 1, p 0, i 0, i 0) p .r9'
  System::Call 'gdiplus::GdiplusStartup(*p .r0, p r9, p 0)'
  System::Free $9
  !insertmacro AV_IMAGEM $AvCoruja "coruja.png" 320 420
  !insertmacro AV_IMAGEM $AvFundoDoBotao "botao.png" 176 46
  !insertmacro AV_FIXO $0 $HWNDPARENT 0x5000000E "" 360 0 320 420
  SendMessage $0 ${STM_SETIMAGE} ${IMAGE_BITMAP} $AvCoruja
FunctionEnd

Function AvInicio
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}

  ; O que já está instalado decide o botão e o rodapé. O `.msi` fica em HKLM.
  Call FindWixInstall
  ${If} $WixSearchResult != ""
    ReadRegStr $AvInstalada HKLM "$WixSearchResult" "DisplayVersion"
  ${Else}
    ReadRegStr $AvInstalada SHCTX "${UNINSTKEY}" "DisplayVersion"
  ${EndIf}
  StrCpy $8 "$(avInstalar)"
  StrCpy $9 "$(avRodape)"
  ${If} $AvInstalada != ""
    nsis_tauri_utils::SemverCompare "${VERSION}" $AvInstalada
    Pop $0
    ${If} $0 = 0
      StrCpy $8 "$(avReinstalar)"
      StrCpy $9 "$(avRodapeIgual)"
    ${ElseIf} $0 = 1
      StrCpy $8 "$(avAtualizar)"
      StrCpy $9 "$(avRodapeJaTem)"
    ${Else}
      StrCpy $8 "$(avVoltar)"
      StrCpy $9 "$(avRodapeNova)"
    ${EndIf}
  ${EndIf}
  ; Numa atualização, o atalho que a pessoa apagou não volta sozinho.
  ${If} $AvAtalho == ""
    StrCpy $AvAtalho 1
    ${If} $AvInstalada != ""
    ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
      StrCpy $AvAtalho 0
    ${EndIf}
  ${EndIf}

  !insertmacro AV_PAGINA
  ; O desenho arredondado fica atrás de um botão de verdade, que o teclado e o leitor de tela alcançam.
  ; Ele tem só o tamanho do texto, porque o nsDialogs não o centraliza; o clique no resto é do desenho.
  CreateFont $1 "Segoe UI Semibold" 11 600
  System::Call 'user32::GetDC(p 0) p .r3'
  System::Call 'gdi32::SelectObject(p r3, p r1) p .r4'
  StrLen $5 "$8"
  System::Call '*(i 0, i 0) p .r6'
  System::Call 'gdi32::GetTextExtentPoint32W(p r3, w r8, i r5, p r6)'
  System::Call '*$6(i .r5, i .r7)'
  System::Free $6
  System::Call 'gdi32::SelectObject(p r3, p r4)'
  System::Call 'user32::ReleaseDC(p 0, p r3)'
  IntOp $5 $5 + 4
  !insertmacro AV_AREA 0 0 176 46
  IntOp $R1 $R3 - $5
  IntOp $R1 $R1 / 2
  IntOp $R2 $R4 - $7
  IntOp $R2 $R2 / 2
  ${NSD_CreateLink} $R1 $R2 $5 $7 "$8"
  Pop $2
  SetCtlColors $2 ${AV_TEXTO} ${AV_BOTAO}
  SendMessage $2 ${WM_SETFONT} $1 1
  ${NSD_OnClick} $2 AvInstalarClique
  !insertmacro AV_CONTROLE $1 Bitmap "" 0 0 176 46 "" ${AV_FUNDO}
  SendMessage $1 ${STM_SETIMAGE} ${IMAGE_BITMAP} $AvFundoDoBotao
  ${NSD_OnClick} $1 AvInstalarClique

  !insertmacro AV_CONTROLE $1 Link "$(avOpcoes)" 196 12 70 22 ${AV_APOIO} ${AV_FUNDO}
  ${NSD_OnClick} $1 AvOpcoesClique
  !insertmacro AV_CONTROLE $AvCampo Text "$INSTDIR" 0 76 262 26 ${AV_TEXTO} ${AV_CAMPO}
  System::Call 'uxtheme::SetWindowTheme(p $AvCampo, w "DarkMode_CFD", p 0)'
  !insertmacro AV_CONTROLE $AvMudar Link "$(avMudar)" 268 78 52 22 ${AV_APOIO} ${AV_FUNDO}
  ${NSD_OnClick} $AvMudar AvMudarClique
  ; Estreita, para o texto dela (o que o leitor de tela diz) não aparecer: o tema ignora a nossa cor. Quem aparece é o rótulo ao lado.
  !insertmacro AV_CONTROLE $AvCaixa Checkbox "$(avAtalho)" 0 118 14 18 ${AV_TEXTO} ${AV_FUNDO}
  ${NSD_SetState} $AvCaixa $AvAtalho
  !insertmacro AV_CONTROLE $AvRotulo Label "$(avAtalho)" 24 118 290 20 ${AV_TEXTO} ${AV_FUNDO}
  ${NSD_OnClick} $AvRotulo AvRotuloClique
  !insertmacro AV_CONTROLE $AvRodape Label "$9" 0 206 320 20 ${AV_DISCRETO} ${AV_FUNDO}

  StrCpy $AvOpcoesAbertas 0
  Call AvMostraOpcoes
  ${NSD_SetFocus} $2
  nsDialogs::Show
FunctionEnd

; A pasta só muda na primeira instalação: trocá-la depois deixaria duas cópias do app.
Function AvMostraOpcoes
  StrCpy $1 ${SW_HIDE}
  ${IfThen} $AvOpcoesAbertas = 1 ${|} StrCpy $1 ${SW_SHOW} ${|}
  ShowWindow $AvCaixa $1
  ShowWindow $AvRotulo $1
  ${IfThen} $AvInstalada != "" ${|} StrCpy $1 ${SW_HIDE} ${|}
  ShowWindow $AvCampo $1
  ShowWindow $AvMudar $1
FunctionEnd

Function AvOpcoesClique
  Pop $0
  IntOp $AvOpcoesAbertas 1 - $AvOpcoesAbertas
  Call AvMostraOpcoes
FunctionEnd

Function AvRotuloClique
  Pop $0
  SendMessage $AvCaixa ${BM_CLICK} 0 0
FunctionEnd

Function AvMudarClique
  Pop $0
  ${NSD_GetText} $AvCampo $1
  nsDialogs::SelectFolderDialog "$(avEscolha)" "$1"
  Pop $1
  ${If} $1 != error
    ${NSD_SetText} $AvCampo "$1\${PRODUCTNAME}"
  ${EndIf}
FunctionEnd

Function AvInstalarClique
  Pop $0
  SendMessage $HWNDPARENT ${WM_COMMAND} 1 0
FunctionEnd

Function AvInicioSai
  ${NSD_GetState} $AvCaixa $AvAtalho
  ${If} $AvInstalada == ""
    ${NSD_GetText} $AvCampo $AvPasta
    ClearErrors
    ${If} $AvPasta != ""
      CreateDirectory "$AvPasta"
      GetTempFileName $0 "$AvPasta"
      Delete "$0"
    ${EndIf}
    ${If} $AvPasta == ""
    ${OrIf} ${Errors}
      MessageBox MB_ICONEXCLAMATION "$(avSemPasta)"
      Abort
    ${EndIf}
    StrCpy $INSTDIR $AvPasta
  ${EndIf}

  ; Com o app aberto, o Tauri pergunta se pode fechá-lo. Aqui, e não no meio da cópia, recusar só volta para esta tela, com o aviso
  ; no rodapé.
  ${NSD_GetText} $AvRodape $9
  ${NSD_SetText} $AvRodape "$(avFecheApp)"
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  ${NSD_SetText} $AvRodape "$9"

  ; O app do `.msi` sai antes, pelo próprio desinstalador. Cancelar lá volta para cá.
  ${If} $WixSearchResult != ""
    ReadRegStr $1 HKLM "$WixSearchResult" "UninstallString"
    HideWindow
    ClearErrors
    ExecWait '$1' $0
    ${IfThen} ${Errors} ${|} StrCpy $0 2 ${|}
    BringToFront
    ${If} $0 <> 0
      ${IfThen} $0 <> 1602 ${|} MessageBox MB_ICONEXCLAMATION "$(unableToUninstall)" ${|}
      Abort
    ${EndIf}
  ${EndIf}

  ; `PageReinstall` vem agora e perguntaria se é para desinstalar antes. Com estes dois modos, ela segue por cima sem perguntar.
  StrCpy $AvPassivo $PassiveMode
  StrCpy $AvAtualizando $UpdateMode
  StrCpy $PassiveMode 1
  StrCpy $UpdateMode 1
FunctionEnd

Function AvRetoma
  ; No modo passivo, `AvInicio` nem abriu e não há o que devolver.
  ${If} $AvPasta$AvInstalada != ""
    StrCpy $PassiveMode $AvPassivo
    StrCpy $UpdateMode $AvAtualizando
  ${EndIf}
  Abort
FunctionEnd

Function AvCopia
  FindWindow $0 "#32770" "" $HWNDPARENT
  SetCtlColors $0 ${AV_TEXTO} ${AV_FUNDO}
  !insertmacro AV_MOVE $0 40 168 320 232
  ; Só a barra (1004) fica. O texto do NSIS (1006) mostraria cada arquivo e cada passo, no idioma dele.
  GetDlgItem $3 $0 1004
  StrCpy $1 0
  ${Do}
    System::Call 'user32::FindWindowExW(p r0, p r1, p 0, p 0) p .r1'
    ${IfThen} $1 = 0 ${|} ${Break} ${|}
    ${IfThen} $1 <> $3 ${|} ShowWindow $1 ${SW_HIDE} ${|}
  ${Loop}
  !insertmacro AV_FIXO $2 $0 0x50000080 "$(avCopiando)" 0 0 300 20
  SetCtlColors $2 ${AV_TEXTO} ${AV_FUNDO}
  SendMessage $HWNDPARENT ${WM_GETFONT} 0 0 $1
  SendMessage $2 ${WM_SETFONT} $1 1
  System::Call 'uxtheme::SetWindowTheme(p r3, w "", w "")'
  System::Call 'user32::SetWindowLong(p r3, i -20, i 0)'
  System::Call 'user32::SetWindowLong(p r3, i -16, i 0x50000001)'
  !insertmacro AV_MOVE $3 0 32 300 8
  SendMessage $3 ${PBM_SETBARCOLOR} 0 ${AV_BARRA_BGR}
  SendMessage $3 ${PBM_SETBKCOLOR} 0 ${AV_CAMPO_BGR}
FunctionEnd

Function AvFim
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
  ${IfThen} $AvAtalho = 1 ${|} Call CreateOrUpdateDesktopShortcut ${|}
  Call RunMainBinary

  !insertmacro AV_PAGINA
  !insertmacro AV_CONTROLE $1 Label "$(avPronto)" 0 0 300 28 ${AV_TEXTO} ${AV_FUNDO}
  CreateFont $2 "Segoe UI Semibold" 13 600
  SendMessage $1 ${WM_SETFONT} $2 1
  !insertmacro AV_CONTROLE $1 Label "$(avAbrindo)" 0 34 300 22 ${AV_APOIO} ${AV_FUNDO}
  ${NSD_CreateTimer} AvFecha 2500
  nsDialogs::Show
FunctionEnd

Function AvFecha
  ${NSD_KillTimer} AvFecha
  SendMessage $HWNDPARENT ${WM_COMMAND} 1 0
FunctionEnd

!macroend

; ---- Ganchos do Tauri ------------------------------------------------------------------------------------------------------------

; Onde o daemon mantém a cópia do `av` (`crates/daemon/src/av_cli.rs`). Ela aparece quando o app abre pela primeira vez.
!define AV_PASTA_DO_AV "$APPDATA\${PRODUCTNAME}\bin"

!macro AV_CONFERE NOME
  !ifndef ${NOME}
    !error "O installer.nsi do Tauri mudou (${NOME}): reveja app/src-tauri/installer/tela.nsh."
  !endif
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro AV_CONFERE AV_TROCOU_INICIO
  !insertmacro AV_CONFERE AV_TROCOU_PASTA
  !insertmacro AV_CONFERE AV_TROCOU_COPIA
  !insertmacro AV_CONFERE AV_TROCOU_FIM
  !insertmacro AV_CONFERE AV_TROCOU_TEXTOS
  !insertmacro AV_PATH_POE "${AV_PASTA_DO_AV}"
!macroend

; Numa atualização, o desinstalador roda só para trocar os arquivos.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    !insertmacro AV_PATH_TIRA "${AV_PASTA_DO_AV}"
  ${EndIf}
!macroend
