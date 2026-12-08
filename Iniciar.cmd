@echo off
setlocal
cd /d "%~dp0"
set "NP_PYTHON=%LOCALAPPDATA%\Programs\Python\Python312\python.exe"
if exist "%NP_PYTHON%" goto selected
set "NP_PYTHON=%LOCALAPPDATA%\Programs\Python\Python311\python.exe"
if exist "%NP_PYTHON%" goto selected
set "NP_PYTHON=%LOCALAPPDATA%\Programs\Python\Python314\python.exe"
if exist "%NP_PYTHON%" goto selected
where python.exe >nul 2>&1
if errorlevel 1 goto missing
set "NP_PYTHON=python.exe"

:selected
"%NP_PYTHON%" -c "import sys, tkinter; raise SystemExit(sys.version_info < (3, 10))" >nul 2>&1
if errorlevel 1 goto missing
set "NP_DEPS=%LOCALAPPDATA%\TELEHD\dependencias-0.1"
if not exist "%NP_DEPS%" mkdir "%NP_DEPS%"
set "PYTHONPATH=%NP_DEPS%"
"%NP_PYTHON%" -c "from importlib.metadata import version; import telethon, qrcode; raise SystemExit(version('Telethon') != '1.45.0' or version('qrcode') != '8.2')" >nul 2>&1
if not errorlevel 1 goto launch
echo Baixando as dependencias da primeira execucao...
"%NP_PYTHON%" -m pip --disable-pip-version-check install --index-url https://pypi.org/simple --target "%NP_DEPS%" --upgrade -r "%~dp0requirements.txt"
if errorlevel 1 goto failed

:launch
"%NP_PYTHON%" "%~dp0app.py"
if errorlevel 1 goto failed
exit /b 0

:missing
echo Instale o Python 3.10 ou mais novo para Windows, com Tcl/Tk e pip.
echo https://www.python.org/downloads/windows/
pause
exit /b 1

:failed
echo Nao foi possivel abrir o aplicativo. Confira a mensagem acima e a conexao com a internet.
pause
exit /b 1
