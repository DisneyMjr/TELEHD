# TELEHD

Drive pessoal para arquivos no Telegram. Identidade visual e edição do TELEHD por Disney Marketing.

Esta versão modifica o [TeleDrive](https://github.com/senapati484/teledrive) de Sayan Senapati e colaboradores, baseado na versão v0.1.5 (`8b42c0a7d317b9d05c1ac3d6976c0a4da8cacbd3`). Esta adaptação de 8 de dezembro de 2026 altera a marca, os ícones, a tela Sobre e a identidade do pacote Windows. Os avisos e a documentação originais estão no [README original](README.upstream.md) e na [licença GPL-3.0 ou posterior](LICENSE).

Os artefatos de [Actions](../../actions) incluem o instalador Windows e o código-fonte correspondente. Para recompilar no Windows, instale Node.js 22, Rust estável e os pré-requisitos do Tauri. Execute `npm ci` e `npm run tauri -- build --bundles nsis`.

O login por QR Code ou telefone segue a implementação original. Para distribuir uma versão do TELEHD aos usuários finais, configure o ID de aplicativo próprio do Telegram conforme a documentação original.

## Unidade no Explorador do Windows

No Windows 10 (versão 1809 ou posterior) e no Windows 11, abra o TELEHD e entre na sua conta. Em **Configurações → Armazenamento → Montar como unidade**, escolha uma letra livre. O TELEHD usa a Cloud Files API do Windows em uma pasta local NTFS.

A unidade aparece em **Este Computador**, por exemplo como `T:`. Os arquivos do Telegram são baixados quando você os abre. Ao copiar arquivos para a unidade, o TELEHD usa sua fila de envios. Para renomear ou excluir arquivos do Telegram, use o TELEHD. Arquivos vazios ficam no computador.

A unidade é desmontada quando o TELEHD bloqueia ou fecha. O Windows utiliza espaço na pasta local do TELEHD para arquivos em cache e arquivos que aguardam envio.
