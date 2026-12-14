@echo off
chcp 65001 >nul
where cargo >nul 2>nul
if errorlevel 1 (
    echo Nie znaleziono Rusta. Zainstaluj go ze strony https://rustup.rs i uruchom ten plik ponownie.
    pause
    exit /b 1
)
echo Kompilowanie launchera (pierwszy raz trwa kilka minut)...
cargo build --release
if errorlevel 1 (
    echo.
    echo Kompilacja nie powiodla sie - sprawdz komunikaty powyzej.
    pause
    exit /b 1
)
copy /Y target\release\mc_launcher.exe "Rust MC Launcher.exe" >nul
echo.
echo Gotowe! Uruchom "Rust MC Launcher.exe"
pause
