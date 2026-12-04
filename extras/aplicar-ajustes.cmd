@echo off
rem Liga os ajustes de desempenho do ROCKSTCHE top1 (so para o seu usuario do Windows).
echo Aplicando ajustes do ROCKSTCHE...
setx VICTORY_POOL_SMALL 1 >nul
echo   VICTORY_POOL_SMALL = 1  (texturas pequenas ocupam menos VRAM)
if %NUMBER_OF_PROCESSORS% GEQ 16 (
    setx VICTORY_THIN_THREADS 8 >nul
    setx VICTORY_LAND_THREADS 4 >nul
    setx VICTORY_JOIN_PARTS 16 >nul
    setx VICTORY_HELPER_PRIORITY 1 >nul
    setx VICTORY_SUBMIT_FRAMES 2 >nul
    echo   Ajustes para processador de 16 threads ou mais: ligados
) else (
    echo   Seu processador tem %NUMBER_OF_PROCESSORS% threads: ajustes de 16 threads nao aplicados
)
echo.
echo Pronto. Feche e abra o ROCKSTCHE.exe para valer.
pause
