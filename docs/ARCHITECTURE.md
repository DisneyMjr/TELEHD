# TeleHD: arquitetura do sistema e referência técnica

O TeleHD é uma unidade de armazenamento em nuvem multiplataforma, com prioridade ao processamento local, construída com **Tauri v2**, **Rust**, **React 19**, **TypeScript** e **GramJS (MTProto)**. Cada conexão vai diretamente do dispositivo do usuário aos centros de dados do Telegram, sem servidor intermediário, servidor de telemetria ou mensalidade própria de armazenamento.

**Adaptação e identidade visual:** Disney Marketing  
**Instagram:** [@disneymkt](https://www.instagram.com/disneymkt/)  
**TikTok:** [@disneymkt](https://www.tiktok.com/@disneymkt)

> Referência técnica adaptada da documentação fornecida. Os nomes internos apresentados devem ser conferidos com o código antes de qualquer migração de dados. As funcionalidades descritas não foram testadas nesta tradução.

## Sumário

1. [Resumo executivo](#1-resumo-executivo)
2. [Visão geral da arquitetura](#2-visão-geral-da-arquitetura)
3. [Decisões de projeto e justificativas](#3-decisões-de-projeto-e-justificativas)
4. [Subsistemas principais e fluxos de dados](#4-subsistemas-principais-e-fluxos-de-dados)
5. [Referência de comandos nativos Rust](#5-referência-de-comandos-nativos-rust)
6. [Características de desempenho e soluções](#6-características-de-desempenho-e-soluções)
7. [Internacionalização e verificação da compilação](#7-internacionalização-e-verificação-da-compilação)

## 1. Resumo executivo

Os canais privados do Telegram oferecem armazenamento de objetos de alta capacidade via MTProto, mas não possuem diretórios hierárquicos, pesquisa virtual, desduplicação, criptografia no cliente ou prévias avançadas de documentos. O TeleHD transforma um canal privado de armazenamento em uma unidade organizada de forma determinística.

| Aspecto | Estratégia de implementação |
| :--- | :--- |
| Transporte de rede | MTProto direto via TLS e GramJS (`src/lib/telegram/client.ts`), sem backend próprio |
| Metadados de diretórios | Fragmentos JSON do esquema v3 compactados com gzip e fixados no canal (`src/lib/storage/indexFormat.ts`) |
| Inicialização rápida | Cache IndexedDB carregado antes da renderização (`src/lib/storage/localIndexCache.ts`) |
| Confidencialidade | Criptografia opcional AES-256-GCM em blocos, formato `TDE1` (`src/lib/secure/e2ee.ts`) |
| E/S nativa e mídia | Escrita atômica Rust, leitura recursiva de diretórios e cache `asset://` (`src-tauri/src/lib.rs`) |
| Plataformas | macOS (`.dmg`), Windows (`.exe`/`.msi`), Linux (`.AppImage`/`.deb`/`.rpm`), Android (`.apk`), iOS (`.ipa`) |

## 2. Visão geral da arquitetura

```mermaid
flowchart TD
  UI["Telas e prévias React 19\n(FileBrowser, FilePreviewModal, Settings)"] --> State["Estados Zustand\n(fileStore, authStore, transferStore, e2ee)"]
  State --> Core["Mecanismos TypeScript"]
  subgraph Core["Mecanismos TypeScript (src/lib/)"]
    Idx["IndexQueue + esquema v3\n(indexQueue.ts, indexFormat.ts, localIndexCache.ts)"]
    Up["Fluxo de envio\n(uploader.ts, uploadCheckpoints.ts, dedupeCheck.ts)"]
    Down["Download com 3 operações paralelas\n(pipelinedDownload.ts, downloader.ts)"]
    Crypto["Criptografia TDE1\n(e2ee.ts)"]
    Back["Backup e sincronização\n(controller.ts, runner.ts, manifest.ts, remoteSync.ts)"]
    Prev["Miniaturas e extratores\n(thumbnails.ts, richPreviewExtractors.ts)"]
  end
  Core -->|"Tauri IPC (invoke)"| Rust["Núcleo Rust Tauri v2 (src-tauri/src/lib.rs)"]
  Core -->|"MTProto direto (TLS 443)"| TG["Centros de dados Telegram\n(Canal privado)"]
  subgraph Rust["Camada nativa Tauri v2"]
    Vault["Cofre JSON e sessão atômicos\n(vault.json, session.json)"]
    FS["E/S em blocos e leitura recursiva\n(read_file_chunk, write_file_chunk, hash_file)"]
    Cache["Cache de prévias e protocol-asset\n($APPLOCALDATA/preview_cache)"]
    OS["Abertura pelo sistema e agendador da bandeja"]
  end
```

### Isolamento do ambiente de execução

As prévias no navegador sem Tauri (`vite dev`) são abstraídas por [bridge.ts](../src/lib/runtime/bridge.ts), com `isTauriRuntime`, `isWebRuntime`, `logVaultState`, `runtimeOpenUrl`, `runtimeGetVersion` e `triggerBrowserBlobDownload`. Assim, testes e desenvolvimento da interface dispensam servidor intermediário ou Docker.

## 3. Decisões de projeto e justificativas

1. **MTProto direto em TypeScript:** o enquadramento do protocolo, empacotamento, criptografia E2EE e análise de documentos são compartilhados entre desktop e dispositivos móveis, sem infraestrutura intermediária nem entrega de tokens de sessão a terceiros.
2. **E/S em blocos com Rust:** `read_file_chunk` e `write_file_chunk` substituem as limitações de escopo do `plugin-fs`, cujas permissões são definidas na compilação. Leituras, SHA-256 e escritas em blocos são delegadas a comandos explícitos Rust, sem ampliar as permissões da WebView. [uploader.ts](../src/lib/telegram/uploader.ts#L4-L9).
3. **IndexQueue com escritor único e empacotamento estável:** o Telegram limita mensagens a 4096 caracteres e aplica `FloodWaitError`. A fila [IndexQueue](../src/lib/storage/indexQueue.ts#L1-L26) serializa alterações por `channelId`, agrupa atualizações e [packWithLayout](../src/lib/storage/indexFormat.ts#L291-L375) preserva os limites dos fragmentos, alterando apenas o último fragmento e o manifesto quando possível.
4. **IndexedDB local e indicador no localStorage:** o `localStorage` é síncrono, limitado a aproximadamente 5 MiB e pode atrasar a renderização. O snapshot IndexedDB e um indicador de prontidão de 1 byte permitem inicialização rápida mesmo com mais de 10 mil arquivos. [localIndexCache.ts](../src/lib/storage/localIndexCache.ts#L6-L112).
5. **Extratores de documentos e arquivos em TypeScript puro:** analisadores XML, OOXML, ODF, RTF, EPUB, TAR e ZIP com `fflate`, sem Chromium headless, LibreOffice ou conversores pesados dependentes do DOM. [richPreviewExtractors.ts](../src/lib/files/richPreviewExtractors.ts).

## 4. Subsistemas principais e fluxos de dados

### 4.1 Autenticação, cofre e isolamento de múltiplas contas

- **Persistência de sessão:** sessões MTProto autenticadas e metadados do telefone são gravados atomicamente por `save_session` e `load_session` ([lib.rs](../src-tauri/src/lib.rs#L60-L82)) e restaurados por [restoreSession](../src/lib/telegram/restoreSession.ts).
- **Cofre chave-valor serializado:** [vault.ts](../src/lib/secure/vault.ts#L36-L85) utiliza uma fila de Promises em memória com `save_vault_value` e `load_vault_value`, isolando canais por conta com `channelIdKey(phone)` (`telegram_channel_id_<phone>`). [stronghold.ts](../src/lib/secure/stronghold.ts#L38-L57) utiliza `tauri-plugin-stronghold` para snapshots criptografados (`stronghold.bin`), quando inicializado.
- **Descoberta de canais em múltiplas pastas:** [searchStorageChannelInDialogs](../src/lib/telegram/channelManager.ts#L37-L61) pesquisa diálogos ativos (`folder: 0`) e arquivados (`folder: 1`) antes de criar um canal privado, evitando bibliotecas separadas entre dispositivos. Nome de marca proposto para novos canais: `TeleHD Storage`.

### 4.2 Catálogo virtual, esquema v3 e IndexQueue

O catálogo reside em mensagens de texto fixadas no canal de armazenamento.

- **Formato de transmissão (`INDEX_VERSION = 3`):** dados compactados com gzip (nível 6), codificados em base64 e identificados por prefixo de índice. O fragmento `0` é o manifesto, contendo IDs de mensagens de continuação codificados por diferenças em base36 (`encodeChunkIds` / `decodeChunkIds`). [indexFormat.ts](../src/lib/storage/indexFormat.ts#L5-L142).
- **Escritor único:** [IndexQueue](../src/lib/storage/indexQueue.ts#L1-L26) permite uma edição ativa por canal, altera fragmentos individualmente quando possível e apresenta estados `idle | saving | retrying | failed` na interface.
- **Recuperação de falhas e arquivos órfãos:** a rotina de inicialização em [bootstrap.ts](../src/lib/telegram/bootstrap.ts#L61-L75) reconcilia marcadores `pendingIndex`, procura envios não indexados e processa exclusões pendentes ([tombstones.ts](../src/lib/storage/tombstones.ts)) antes de liberar gravações (`isIndexReady`).
- **Carregamento antes da renderização:** [App.tsx](../src/App.tsx#L93-L116) usa `hasCachedFilesHint()` e `loadCachedFilesSnapshot()` para recuperar o snapshot IndexedDB, migrando automaticamente o `localStorage` legado e exibindo a grade antes da inicialização da rede.

### 4.3 Fluxo de envio: pontos de retomada, desduplicação e divisão em segmentos

1. **Pré-verificação e SHA-256:** [dedupeCheck.ts](../src/lib/upload/dedupeCheck.ts) verifica primeiro o tamanho (`hasUploadDuplicateSizeCandidate`). Para arquivos abaixo de `MANUAL_UPLOAD_HASH_CAP_BYTES` (2 GiB), calcula SHA-256 e, quando encontra correspondência (`findUploadDuplicateMatch`), clona mensagens existentes (`cloneTelegramFileMessages`) sem reenviar bytes do arquivo.
2. **Planejamento de segmentos:** [uploader.ts](../src/lib/telegram/uploader.ts#L33-L70) respeita `FREE_MAX_FILE_PARTS = 4000`, `PREMIUM_MAX_FILE_PARTS = 8000` e `UPLOAD_CHUNK_SIZE = 512 KiB`, com limites seguros `SAFE_FREE_SEGMENT_BYTES = 1.900 MiB` e `SAFE_PREMIUM_SEGMENT_BYTES = 3.800 MiB`, reservando espaço para `TDE1`. Arquivos maiores são divididos em partes ordenadas `TeleFileSegment[]`.
3. **Envios simultâneos e retomada:** `DEFAULT_BIG_PART_CONCURRENCY = 3`; [uploadCheckpoints.ts](../src/lib/upload/uploadCheckpoints.ts) persiste o estado de retomada por arquivo para aproveitar segmentos concluídos após interrupções.

### 4.4 Downloads paralelos e acesso por intervalo

```mermaid
sequenceDiagram
  participant UI as Download / Prévia
  participant Pipe as iteratePipelinedDownloadParts (concorrência=3)
  participant TG as Telegram upload.GetFile
  participant Dec as StreamDecryptor (TDE1)
  participant Disk as Rust write_file_chunk / Buffer
  UI->>Pipe: Solicita intervalo [startOffset, endOffset]
  par Até 3 RPCs alinhadas de 512 KiB
    Pipe->>TG: GetFile(offset = N * 512 KiB)
    Pipe->>TG: GetFile(offset = (N+1) * 512 KiB)
    Pipe->>TG: GetFile(offset = (N+2) * 512 KiB)
  end
  Note over Pipe,TG: Trata migração de DC, FloodWait (3 para 1) e atualização FILEREF
  TG-->>Pipe: Entrega blocos ordenados
  Pipe->>Dec: Descriptografa quadros AEAD de 512 KiB (se TDE1)
  Dec-->>Disk: Grava em lotes (2 MiB desktop / 512 KiB Android)
```

- [iteratePipelinedDownloadParts](../src/lib/telegram/pipelinedDownload.ts#L86-L310) mantém até 3 chamadas `upload.GetFile` simultâneas (`DEFAULT_DOWNLOAD_CONCURRENCY = 3`), reduz concorrência em `FloodWaitError`, redireciona em `FileMigrateError`, atualiza referências expiradas (`FILEREF_UPGRADE_NEEDED`) e entrega bytes em ordem crescente de deslocamento.
- [downloader.ts](../src/lib/telegram/downloader.ts#L40-L43) agrupa escritas Rust (2 MiB no desktop e 512 KiB no Android para reduzir sobrecarga JNI/base64), oferece `downloadFilePrefixToBuffer` (64 KiB para identificação de cabeçalhos e 3 MiB para texto) e transmite vídeos, áudios e PDFs grandes para `$APPLOCALDATA/preview_cache`, servido por `asset://` com intervalos HTTP 206.

### 4.5 Segurança e criptografia `TDE1` no cliente

- **Formato TDE1 de conhecimento zero:** [e2ee.ts](../src/lib/secure/e2ee.ts#L4-L312).
  - Derivação da chave mestra via `PBKDF2-SHA256` (150.000 iterações), com verificação de marcador de validação antes do desbloqueio.
  - Cabeçalho `TDE1` de 32 bytes (`E2EE_HEADER_BYTES = 32`), seguido de blocos de até 512 KiB de texto claro (`E2EE_BLOCK_SIZE`), com 4 bytes de comprimento e etiqueta de autenticação AES-256-GCM de 16 bytes (`E2EE_FRAME_OVERHEAD = 20`), IVs e AAD vinculados ao índice do bloco.
  - `parseE2eeHeader` e `computeE2eeSeekPlan` permitem acessar qualquer deslocamento de texto claro diretamente nos limites dos blocos criptografados, sem descriptografar os anteriores.
- **Sanitização e segurança local:** Markdown e HTML extraído do Office passam por [sanitizePreviewHtml](../src/lib/files/sanitizeHtml.ts), com DOMPurify removendo `<script>`, `<iframe>`, `style` e manipuladores de eventos embutidos. Prévias HTML não sanitizadas usam `<iframe sandbox="" srcDoc={...} />` com scripts desativados. `sanitize_preview_cache_filename` e `canonicalize` em [lib.rs](../src-tauri/src/lib.rs#L1290) impedem travessia de diretórios no cache.

### 4.6 Backups automáticos de pastas e sincronização entre dispositivos

- **Exclusão mútua:** [startBackup](../src/lib/backup/controller.ts#L26-L55) serializa acionamentos manuais, agendados e de recuperação, com cancelamento via `AbortController`.
- **Manifesto com diário (v2):** [manifest.ts](../src/lib/backup/manifest.ts#L15-L60) mantém snapshots por canal (`generation`, `entries`, `garbage`) em `<app-data>/backup_manifests/`, acrescentando linhas JSON incrementais para evitar reenvios após interrupções.
- **Backup por alteração (desktop):** [watch.ts](../src/lib/backup/watch.ts) utiliza monitor recursivo nativo ([backup_watch.rs](../src-tauri/src/backup_watch.rs), crate `notify`), agrupando eventos. Caminhos alterados são verificados por hash mesmo com tamanho/data de modificação iguais. Falhas são repetidas após 1/5/15/60 minutos; ausência de pasta de origem não provoca repetição. Pastas sem monitoramento são reconectadas a cada 5 minutos e uma nova varredura ocorre a cada 6 horas.
- **Limites do Telegram:** `FLOOD_WAIT` superior às tentativas do uploader pausa toda a execução até o prazo informado pelo Telegram, repetindo o mesmo arquivo. A interface mostra contagem regressiva.
- **Revinculação e versões:** arquivos existentes são revinculados por localização, tamanho e SHA-256 (ou horário de envio quando não há hash), evitando duplicações ao reconstruir manifestos. Arquivos movidos ou renomeados com hash correspondente são movidos no catálogo sem reenvio. Mantêm-se as últimas 5 versões (`ManifestEntryV2.versions`), inclusive para arquivos segmentados, disponíveis para download na janela de informações; versões antigas são removidas.
- **Exclusão local após backup (opcional, desktop):** após salvar o índice no Telegram, arquivos cujo tamanho/data correspondam ao manifesto e cuja mensagem seja confirmada são enviados a `delete_backed_up_files` ([backup_cleanup.rs](../src-tauri/src/backup_cleanup.rs)). O comando verifica novamente se são arquivos regulares, inalterados e estritamente dentro da pasta de backup antes de excluir; remove subpastas vazias, nunca a raiz.
- **Sincronização remota somente leitura:** [remoteSync.ts](../src/lib/sync/remoteSync.ts#L30) consulta revisões do índice a cada 30.000 ms (`POLL_INTERVAL_MS`) após a inicialização, com buscas incrementais para evitar conflitos de gravação entre dispositivos.

### 4.7 Miniaturas e prévias universais no aplicativo

- **Miniaturas:** [thumbnails.ts](../src/lib/files/thumbnails.ts) gera JPEG de até 320 px durante o envio (imagens e vídeos reproduzíveis no navegador de até 40 MiB). Agrupa `getMessages` em até 20 IDs por RPC, suporta `PhotoSizeProgressive` e `PhotoSize` por `.type`, valida assinaturas de imagens raster (`isValidRasterImageBytes`) e usa fila alternativa de 2 workers para imagens sem miniatura (até 5 MiB), vídeos (até 12 MiB) e primeira página de PDF (até 8 MiB via `pdfjsLib`).
- **Visualizador universal:** [FilePreviewModal.tsx](../src/components/preview/FilePreviewModal.tsx).
  - Documentos `.docx`, `.odt`, `.rtf`, `.epub` até 50 MiB via [RichDocumentSheet.tsx](../src/components/preview/RichDocumentSheet.tsx).
  - Planilhas `.xlsx` e `.ods` até 40 MiB, com seleção de abas e [CsvTableViewer.tsx](../src/components/preview/CsvTableViewer.tsx).
  - Apresentações `.pptx` e `.odp` até 60 MiB, com cartões ordenados de slides e notas do apresentador.
  - Arquivos `.zip`, `.tar`, `.tar.gz`, `.tgz`, `.gz`, `.jar`, `.apk`, `.ipa` até 80 MiB, com navegador filtrável e prévias internas via [ArchiveExplorer.tsx](../src/components/preview/ArchiveExplorer.tsx).
  - Código, Markdown, HTML, texto e mídia: CodeMirror 6 (`CodeEditor.tsx`), Highlight.js (`SyntaxHighlighter.tsx`), decodificação UTF-8/UTF-16LE/UTF-16BE (`decodeTextBuffer`), conversão HEIC para JPEG, PDF.js multipágina (`PdfViewer.tsx`) e alternativa universal `asset://` para Blob em macOS, Windows, Linux, Android e iOS.

## 5. Referência de comandos nativos Rust

Definidos em [src-tauri/src/lib.rs](../src-tauri/src/lib.rs). Compilações desktop adicionam `tray-icon`; todas incluem `protocol-asset` conforme [Cargo.toml](../src-tauri/Cargo.toml#L31-L47).

| Grupo | Comandos Tauri `invoke` | Responsabilidade |
| :--- | :--- | :--- |
| Sessão e cofre | `save_session`, `load_session`, `clear_session`, `clear_session_only`, `save_vault_value`, `load_vault_value`, `delete_vault_value`, `quarantine_vault_value`, `log_vault_state`, `get_vault_state` | Armazenamento JSON atômico de credenciais e sessões protegido por mutex, com registros de diagnóstico mascarados |
| Backup e manifestos | `load_backup_manifest`, `save_backup_manifest`, `append_backup_manifest_journal`, `quarantine_backup_manifest`, `start_backup_scheduler`, `stop_backup_scheduler`, `read_dir_recursive`, `cancel_backup_walk`, `start_backup_watch`, `stop_backup_watch`, `delete_backed_up_files` | Diário de backup local, leitura cancelável de diretórios, intervalos em segundo plano, monitoramento desktop (`notify`) e exclusão local validada após backup |
| E/S em blocos | `get_app_data_dir`, `read_file_chunk`, `hash_file`, `write_file_binary`, `write_file_chunk` | Leitura/escrita em blocos sem escopo predefinido e SHA-256 em fluxo em pool de workers bloqueantes |
| Cache de prévias | `get_preview_cache_path`, `check_preview_cache`, `cleanup_preview_cache` | Caminhos sanitizados preservando extensões e limpeza limitada por LRU |
| Integração com o sistema | `open_file_in_system_viewer`, `open_telegram_app` | Abertura de visualizadores padrão e links para clientes nativos do Telegram |

## 6. Características de desempenho e soluções

| Gargalo | Solução implementada na arquitetura de referência | Referência |
| :--- | :--- | :--- |
| Inicialização lenta com catálogos grandes | Snapshot IndexedDB carregado antes da interface principal | [localIndexCache.ts](../src/lib/storage/localIndexCache.ts#L153) |
| `FLOOD_WAIT` ao salvar catálogo | Gzip, IDs por diferenças, fila FIFO com agrupamento e empacotamento estável | [indexFormat.ts](../src/lib/storage/indexFormat.ts#L291), [indexQueue.ts](../src/lib/storage/indexQueue.ts#L6) |
| Reenvios duplicados | Filtro por tamanho, SHA-256 e clonagem de mensagens | [dedupeCheck.ts](../src/lib/upload/dedupeCheck.ts#L52) |
| Latência MTProto de fluxo único | 3 workers simultâneos `upload.GetFile` / `SaveBigFilePart`, com redução adaptativa | [pipelinedDownload.ts](../src/lib/telegram/pipelinedDownload.ts#L6), [uploader.ts](../src/lib/telegram/uploader.ts#L40) |
| Acesso aleatório criptografado | Cálculo direto do quadro AEAD de 512 KiB + 20 B | [e2ee.ts](../src/lib/secure/e2ee.ts#L277) |
| Travamentos na rolagem e excesso de RPCs | Cartões progressivos (80 iniciais, `content-visibility: auto`), lotes de 20 IDs em `getMessages` e atualizações de interface em lotes de 50 ms | [thumbnails.ts](../src/lib/files/thumbnails.ts#L18), [FileBrowser.tsx](../src/components/files/FileBrowser.tsx) |

## 7. Internacionalização e verificação da compilação

- **Localização:** [src/i18n/index.ts](../src/i18n/index.ts#L22-L34) suporta 11 localidades (`en`, `pt-BR`, `es`, `zh-TW`, `zh-CN`, `hi`, `fr`, `id`, `ja`, `de`, `ru`) em 8 namespaces JSON (`auth`, `common`, `drive`, `files`, `messages`, `preview`, `settings`, `support`).
- **Comandos de verificação:**

```bash
# 1. Executar testes do frontend e do protocolo (Vitest)
npm test

# 2. Verificar tipos TypeScript e gerar a compilação de produção Vite
npm run build

# 3. Verificar e testar comandos do backend Rust
cargo test --manifest-path src-tauri/Cargo.toml
```

---

**TeleHD | Disney Marketing**
