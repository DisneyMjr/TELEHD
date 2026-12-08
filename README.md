# TELEHD

Gerenciador de documentos do Telegram para Windows. A página inicial mostra os documentos de Mensagens salvas. Seus canais privados aparecem como pastas. Criar uma pasta abre um canal privado na sua conta. Os envios e downloads passam pelo Telegram.

## Primeira vez

1. Na aba **Actions** deste repositório, abra uma compilação concluída de **Compilar TELEHD para Windows** e baixe o artefato **TELEHD-Windows-x64**. Extraia o ZIP e execute `TELEHD.exe`. Para rodar pelo código-fonte, use `Iniciar.cmd` com Python 3.10 ou superior para Windows, Tcl/Tk e pip.
2. Abra [my.telegram.org](https://my.telegram.org), entre na sua conta e abra **API development tools**. Crie um aplicativo para obter o **API ID** e o **API Hash**. Informe essas credenciais na janela do TELEHD.
3. Escolha **Código QR** ou **Celular**. Para QR, no Telegram do celular abra **Configurações → Dispositivos → Conectar dispositivo desktop**. Para celular, digite o número com código do país e DDD e informe o código recebido. Se o Telegram pedir sua senha de verificação em duas etapas, digite-a na janela.

## Arquivos e sessão

- **Enviar arquivos** aceita vários documentos de 1 byte a 2 GB por arquivo. O envio mantém o arquivo como documento. Use **Buscar** para buscar dentro da pasta aberta.
- Use **Baixar selecionado** ou dê dois cliques para escolher onde salvar. O app só substitui o destino quando o download chega completo.
- **Atualizar pastas** consulta os canais do Telegram. As pastas são canais privados criados pela própria conta. O app lista documentos e opera na pasta aberta.
- A sessão e as credenciais da API ficam protegidas pelo Windows no perfil do usuário. Se o Windows não puder protegê-las, a sessão vale apenas enquanto o app estiver aberto. **Sair da conta** encerra a sessão no Telegram e remove a cópia local. O código de confirmação e a senha de duas etapas são usados durante o login.

Implementação própria, com interface original. Referências funcionais [Telegram Drive](https://github.com/caamer20/Telegram-Drive) e TeleDrive. Integração por [Telethon](https://docs.telethon.dev/en/stable/), com QR gerado no computador.
