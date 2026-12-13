; Rust Translator installer hooks
; After installing, download the default OCR languages for Windows' built-in text recognition:
; zh-TW, zh-CN, en-US, ja-JP, de-DE, fr-FR, es-ES (only the ones that are missing).
; Windows asks for administrator permission once. If the user says no, the app will offer
; to install them again on first launch.
; The encoded command is generated from LANGS in src/ocr.rs (a unit test checks they match).

!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "Downloading OCR languages: zh-TW zh-CN en ja de fr es (may take a few minutes)..."
  ExecShellWait "runas" "powershell.exe" "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -EncodedCommand ZgBvAHIAZQBhAGMAaAAoACQAYwAgAGkAbgAgACcAegBoAC0AVABXACcALAAnAHoAaAAtAEMATgAnACwAJwBlAG4ALQBVAFMAJwAsACcAagBhAC0ASgBQACcALAAnAGQAZQAtAEQARQAnACwAJwBmAHIALQBGAFIAJwAsACcAZQBzAC0ARQBTACcAKQB7ACQAbgA9ACIATABhAG4AZwB1AGEAZwBlAC4ATwBDAFIAfgB+AH4AJAB7AGMAfQB+ADAALgAwAC4AMQAuADAAIgA7AHQAcgB5AHsAaQBmACgAKABHAGUAdAAtAFcAaQBuAGQAbwB3AHMAQwBhAHAAYQBiAGkAbABpAHQAeQAgAC0ATwBuAGwAaQBuAGUAIAAtAE4AYQBtAGUAIAAkAG4AKQAuAFMAdABhAHQAZQAgAC0AbgBlACAAJwBJAG4AcwB0AGEAbABsAGUAZAAnACkAewBBAGQAZAAtAFcAaQBuAGQAbwB3AHMAQwBhAHAAYQBiAGkAbABpAHQAeQAgAC0ATwBuAGwAaQBuAGUAIAAtAE4AYQBtAGUAIAAkAG4AfABPAHUAdAAtAE4AdQBsAGwAfQB9AGMAYQB0AGMAaAB7AH0AfQA=" SW_HIDE
  DetailPrint "OCR languages done."
!macroend
