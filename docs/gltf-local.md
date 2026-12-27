# Importação de glTF com arquivos locais

O Forge lê um arquivo `.gltf` 2.0, seus buffers e imagens PNG ou JPEG. Uma cena pode usar vários buffers e combinar imagens por URI com imagens já armazenadas em `bufferView`. Coloque os arquivos no diretório do modelo ou em subdiretórios dele. Por exemplo, um modelo em `cena/herói.gltf` pode usar `./dados/corpo.bin` e `texturas/azul%20e%20verde.png`.

## Conversão e preservação

A importação converte o conjunto em um GLB autocontido em memória, antes da publicação. O Forge valida cada intervalo no buffer de origem, alinha os recursos em quatro bytes e atualiza os índices e deslocamentos. As vistas originais conservam sua ordem. Cada imagem externa gera uma vista adicional com a codificação original. Recursos repetidos pelo mesmo caminho decodificado compartilham bytes. Os arquivos de entrada permanecem intactos.

O hash da origem e a política `exact` referem-se **ao GLB produzido na importação**. A árvore de arquivos e a grafia do JSON original ficam fora desse contrato. O Forge ordena os objetos e serializa os números segundo a representação de `serde_json`. Quando vários buffers têm nomes ou metadados, o GLB mantém suas descrições sem URI em `/buffers/0/extras/ronin_source_buffers`, com o deslocamento de cada um. As demais políticas de edição seguem as regras do GLB depois da conversão.

## Limites e falhas

- O diretório do modelo é a raiz. Cada URI é relativa, com separadores `/`, texto UTF-8, espaços literais ou escapes percentuais simples. O sinal `+` é literal.
- Caminhos absolutos, travessia por `..`, links simbólicos, acesso a `.forge`, caracteres de controle, separadores codificados, consultas, fragmentos e escapes aninhados são recusados. Esquemas como `https:`, `file:` e `data:` ficam desabilitados.
- No macOS, a abertura usa `openat` com `O_NOFOLLOW_ANY`. No Linux, usa `openat2` com `RESOLVE_NO_SYMLINKS`, `RESOLVE_NO_MAGICLINKS` e, para os arquivos sob a raiz aberta, `RESOLVE_BENEATH`. Cada leitura usa o descritor aberto durante essa resolução. A ausência de uma implementação de abertura restrita, inclusive em Windows, retorna `E_EXTERNAL_UNSUPPORTED`.
- O limite por arquivo e para o GLB final é de 256 MiB. Até 4.096 caminhos de recursos distintos são permitidos, cada URI com até 4.096 bytes e 256 componentes. Buffers precisam corresponder a `byteLength`, admitindo até três bytes zero de preenchimento ao final.
- O Forge confere a assinatura e o MIME da imagem, limita as dimensões a 8.192 px por lado e usa o orçamento agregado de 512 MiB antes de decodificar os dados completos. A leitura verifica cancelamento a cada 64 KiB.
- Extensões externas ou opacas podem conter referências que mudariam de sentido ao reunir os buffers. Essa rota recusa extensões com `E_EXTENSION_UNSUPPORTED`. Os limites do perfil GLB também se aplicam ao resultado.
- Um recurso ausente devolve `E_IO` com a referência JSON. Um intervalo inválido devolve `E_RANGE`. Uma variação detectável de tamanho ou data de modificação durante a leitura interrompe a importação. Arquivos diferentes podem ter sido abertos em instantes diferentes.

## Verificação

Execute `cargo test --locked -p ronin-forge --lib external`. O teste de referência cria o herói em memória, separa dois buffers e uma textura PNG, usa subdiretórios, espaços e caracteres Unicode e exige igualdade byte a byte entre o GLB reconstituído e o gerado pelo corpus. Os testes também cobrem JPEG, falta de arquivos, objetos grandes, intervalos entre buffers, dados truncados e substituição de diretório e arquivo por links durante a leitura.
