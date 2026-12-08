# TELEHD

Gerenciador de documentos do Telegram para Windows. A página inicial mostra os documentos de Mensagens salvas. Seus canais privados aparecem como pastas. Criar uma pasta abre um canal privado na sua conta. Os envios e downloads passam pelo Telegram.

## Primeira vez

1. Na aba **Actions**, abra uma compilação concluída de **Compilar TELEHD para Windows** e baixe **TELEHD-Windows-x64**. Extraia o ZIP e execute `TELEHD.exe`.
2. Escolha **Código QR** ou **Celular**. Para QR, no Telegram do celular abra **Configurações → Dispositivos → Conectar dispositivo desktop**. Para celular, digite o número com código do país e DDD e informe o código recebido. Se o Telegram pedir sua senha de verificação em duas etapas, digite-a na janela.

## Compilação com login direto

Registre uma aplicação em [my.telegram.org](https://my.telegram.org), na área **API development tools**. No repositório, abra **Settings → Secrets and variables → Actions** e crie os segredos `TELEHD_API_ID` e `TELEHD_API_HASH`. Abra **Compilar TELEHD para Windows** em **Actions** e selecione **Run workflow** com o login direto ativado. A configuração é incluída no executável e fica fora do código-fonte. O arquivo compilado pode ser inspecionado por quem o recebe. Distribua este pacote com acesso controlado.

O artefato **TELEHD-Windows-x64-API-manual** e a execução padrão pelo código-fonte com `Iniciar.cmd` pedem um API ID e um API Hash próprios na primeira abertura. Para usar o código-fonte, instale Python 3.10 ou superior para Windows, Tcl/Tk e pip.

## Arquivos e sessão

- **Enviar arquivos** aceita vários documentos de 1 byte a 2 GB por arquivo. O envio mantém o arquivo como documento. Use **Buscar** para buscar dentro da pasta aberta.
- Use **Baixar selecionado** ou dê dois cliques para escolher onde salvar. O app só substitui o destino quando o download chega completo.
- **Atualizar pastas** consulta os canais do Telegram. As pastas são canais privados criados pela própria conta. O app lista documentos e opera na pasta aberta.
- A sessão e as credenciais da API ficam protegidas pelo Windows no perfil do usuário. Se o Windows não puder protegê-las, a sessão vale apenas enquanto o app estiver aberto. **Sair da conta** encerra a sessão no Telegram e remove a cópia local. O código de confirmação e a senha de duas etapas são usados durante o login.

Implementação própria, com interface original. Referências funcionais [TeleDrive](https://github.com/senapati484/teledrive) e [Telegram Drive](https://github.com/caamer20/Telegram-Drive). Integração por [Telethon](https://docs.telethon.dev/en/stable/), com QR gerado no computador.
