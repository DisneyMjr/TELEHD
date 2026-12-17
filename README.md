# TELEHD

Drive pessoal para arquivos no Telegram. Identidade visual e edição do TELEHD por Disney Marketing.

Esta versão modifica o [TeleDrive](https://github.com/senapati484/teledrive) de Sayan Senapati e colaboradores, baseado na versão v0.1.5 (`8b42c0a7d317b9d05c1ac3d6976c0a4da8cacbd3`). Esta adaptação de 8 de dezembro de 2026 altera a marca, os ícones, a tela Sobre e a identidade do pacote Windows. Os avisos e a documentação originais estão no [README original](README.upstream.md) e na [licença GPL-3.0 ou posterior](LICENSE).

Os artefatos de [Actions](../../actions) incluem o instalador Windows e o código-fonte correspondente. Para recompilar no Windows, instale Node.js 22, Rust estável e os pré-requisitos do Tauri. Execute `npm ci` e `npm run tauri -- build --bundles nsis`.

O login por QR Code ou telefone segue a implementação original. Para distribuir uma versão do TELEHD aos usuários finais, configure o ID de aplicativo próprio do Telegram conforme a documentação original.

## Unidade no Explorador do Windows

Instale o [WinFsp](https://winfsp.dev/download/). Abra o TELEHD, entre na sua conta e vá em **Configurações → Armazenamento → Montar como unidade**. Escolha uma letra livre. O instalador Windows e o pacote portátil incluem o rclone.

Abra a letra escolhida em **Este Computador**. O TELEHD lê o conteúdo do Telegram sob demanda e usa a fila de envios do aplicativo quando você copia arquivos para a unidade. A unidade depende da sessão ativa e é desmontada quando o TELEHD bloqueia ou é fechado. Quando você remove arquivos pelo Explorador, eles vão para a lixeira do TELEHD. Arquivos vazios seguem a limitação da fila de envios do aplicativo.
