@echo off
chcp 65001 >nul
cd /d "%~dp0"
rem Впишите свой репозиторий (логин/valplayer), чтобы плеер получал обновления.
if not defined VAL_REPO set VAL_REPO=
cargo build --release || (pause & exit /b 1)
if not exist dist mkdir dist
copy /y target\release\valplayer.exe dist\valplayer-setup.exe
explorer dist
