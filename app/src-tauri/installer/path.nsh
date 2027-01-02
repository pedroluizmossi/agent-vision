; O `av` no PATH do usuário (ADR 0119): a pasta que entra é a da cópia que o daemon mantém, e não a do app, para um `av` aberto não
; travar a atualização.
;
; O valor do registro é lido e gravado num buffer do Windows, e nunca numa variável do NSIS: ela corta em 1024 caracteres, e um PATH
; mais longo voltaria mutilado. O tipo (`REG_SZ` ou `REG_EXPAND_SZ`) e o resto do texto ficam como estavam.

!include LogicLib.nsh
!include WinMessages.nsh

!ifndef AV_PATH_CHAVE
  !define AV_PATH_CHAVE "Environment" ; o teste usa outra
!endif

; Abre o valor. Deixa em $1 a chave, em $2 o tipo e em $3 o buffer com `;<PATH>;` (zero se não deu para ler, e aí nada é gravado).
!macro AV_PATH_LE
  StrCpy $3 0
  System::Call 'advapi32::RegOpenKeyExW(p 0x80000001, w "${AV_PATH_CHAVE}", i 0, i 0x2001F, *p .r1) i .r0'
  ${If} $0 = 0
    System::Call 'advapi32::RegQueryValueExW(p r1, w "Path", p 0, *i .r2, p 0, *i .r4) i .r0'
    ${If} $0 = 2 ; ainda não existe
      StrCpy $0 0
      StrCpy $2 2
      StrCpy $4 0
    ${EndIf}
    ${If} $0 = 0
    ${AndIf} $2 >= 1
    ${AndIf} $2 <= 2
      IntOp $5 $4 + 4096
      System::Alloc $5
      Pop $3
      System::Call 'kernel32::lstrcatW(p r3, w ";")'
      ${If} $4 > 0
        IntPtrOp $6 $3 + 2
        System::Call 'advapi32::RegQueryValueExW(p r1, w "Path", p 0, p 0, p r6, *i r4) i .r0'
      ${EndIf}
      ${If} $0 = 0
        System::Call 'kernel32::lstrcatW(p r3, w ";")'
      ${Else}
        System::Free $3
        StrCpy $3 0
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

; Tira os `;` que `AV_PATH_LE` pôs nas pontas, grava o que sobrou e avisa as janelas abertas.
!macro AV_PATH_GRAVA
  System::Call 'kernel32::lstrlenW(p r3) i .r5'
  IntPtrOp $6 $3 + 2
  ${If} $5 <= 1
    System::Call 'advapi32::RegDeleteValueW(p r1, w "Path")'
  ${Else}
    IntOp $7 $5 - 1
    IntOp $7 $7 * 2
    IntPtrOp $8 $3 + $7
    System::Call '*$8(&i2 0)'
    System::Call 'advapi32::RegSetValueExW(p r1, w "Path", i 0, i r2, p r6, i r7)'
  ${EndIf}
  SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=5000
!macroend

!macro AV_PATH_FECHA
  ${If} $3 <> 0
    System::Free $3
  ${EndIf}
  ${If} $1 <> 0
    System::Call 'advapi32::RegCloseKey(p r1)'
  ${EndIf}
!macroend

; Acrescenta `PASTA` no fim, se ela ainda não está lá: o `av` que a pessoa já tem no PATH continua valendo.
!macro AV_PATH_POE PASTA
  StrCpy $9 "${PASTA}"
  StrCpy $1 0
  !insertmacro AV_PATH_LE
  ${If} $3 <> 0
    System::Call 'shlwapi::StrStrIW(p r3, w ";$9;") p .r7'
    ${If} $7 = 0
      ; Com o PATH vazio ou já terminado em `;` (o de um Windows recém-instalado), o buffer acaba em `;;`: um deles serve de separador.
      ; O `;` do fim continua no fim, para desinstalar devolver o texto igual.
      StrCpy $R0 "$9;"
      System::Call 'kernel32::lstrlenW(p r3) i .r5'
      IntOp $7 $5 - 2
      IntOp $7 $7 * 2
      IntPtrOp $8 $3 + $7
      System::Call '*$8(&i2 .r6)'
      ${If} $6 = 59
        IntPtrOp $8 $8 + 2
        System::Call '*$8(&i2 0)'
        ${IfThen} $5 > 2 ${|} StrCpy $R0 "$9;;" ${|}
      ${EndIf}
      System::Call 'kernel32::lstrcatW(p r3, w R0)'
      !insertmacro AV_PATH_GRAVA
    ${EndIf}
  ${EndIf}
  !insertmacro AV_PATH_FECHA

  ; E no ambiente deste processo, que o app aberto no fim da instalação herda.
  System::Alloc 73728
  Pop $3
  System::Call 'kernel32::GetEnvironmentVariableW(w "PATH", p r3, i 32000) i .r0'
  ${If} $0 > 0
  ${AndIf} $0 < 32000
    System::Call 'shlwapi::StrStrIW(p r3, w "$9") p .r7'
    ${If} $7 = 0
      System::Call 'kernel32::lstrcatW(p r3, w ";$9")'
      System::Call 'kernel32::SetEnvironmentVariableW(w "PATH", p r3)'
    ${EndIf}
  ${EndIf}
  System::Free $3
!macroend

; Tira toda ocorrência exata de `PASTA`.
!macro AV_PATH_TIRA PASTA
  StrCpy $9 "${PASTA}"
  StrCpy $1 0
  !insertmacro AV_PATH_LE
  ${If} $3 <> 0
    StrCpy $R0 0
    StrLen $R1 ";$9"
    IntOp $R1 $R1 * 2
    ${Do}
      System::Call 'shlwapi::StrStrIW(p r3, w ";$9;") p .r7'
      ${IfThen} $7 = 0 ${|} ${Break} ${|}
      ; O que vem depois, com o `;` da frente, toma o lugar dela.
      StrCpy $R0 1
      IntPtrOp $8 $7 + $R1
      System::Call 'kernel32::lstrlenW(p r8) i .r5'
      IntOp $5 $5 + 1
      IntOp $5 $5 * 2
      System::Call 'kernel32::RtlMoveMemory(p r7, p r8, i r5)'
    ${Loop}
    ${If} $R0 = 1
      !insertmacro AV_PATH_GRAVA
    ${EndIf}
  ${EndIf}
  !insertmacro AV_PATH_FECHA
!macroend
