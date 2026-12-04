@echo off
rem Desfaz o aplicar-ajustes.cmd.
for %%v in (VICTORY_POOL_SMALL VICTORY_THIN_THREADS VICTORY_LAND_THREADS VICTORY_JOIN_PARTS VICTORY_HELPER_PRIORITY VICTORY_SUBMIT_FRAMES) do reg delete HKCU\Environment /v %%v /f >nul 2>&1
echo Ajustes removidos. Feche e abra o ROCKSTCHE.exe.
pause
