# Ronin SDK para macOS em Apple Silicon

O kit reúne o compilador de jogos, o player, a biblioteca de autoria do Forge integrada à CLI Rust e o transporte MCP por entrada e saída padrão. Este pacote local destina-se a desenvolvimento e teste. O material original do Ronin está sob MIT ou Apache-2.0, à sua escolha. As cópias dos exemplos e os novos projetos incluem `RONIN-LICENSES.txt`. O kit binário local não foi publicado, notarizado ou assinado para distribuição.

## Instalação local

Mantenha a pasta `RoninSDK` inteira. Abra o Terminal dentro dela e execute os comandos abaixo. Eles ajustam o PATH somente para a sessão atual. A autoria dos scripts exige Node no PATH. A validação local usou Node 26.15.1. O kit já inclui os módulos necessários de TypeScript 5.9.3 e esbuild 0.25.12 para macOS arm64. A instalação dispensa downloads, npm, Cargo, um editor específico e credenciais.

```sh
export RONIN_SDK="$PWD"
export PATH="$RONIN_SDK/bin:$PATH"
unset RONIN_TS_TOOLS
node --version
ronin capabilities --json
ronin schema scenario --json
ronin schema distribution --json
```

Escolha uma pasta gravável fora do kit. O exemplo abaixo cria um projeto novo. O modelo reserva uma pasta `dist` vazia para a primeira compilação.

```sh
mkdir -p "$HOME/Jogos Ronin"
cd "$HOME/Jogos Ronin"
ronin new prototype --template third-person
cd prototype
ronin check --json
ronin test --scenario walk --headless --json
ronin build --target host --release --out dist --json
./dist/ronin-player
```

Mantenha cada versão do jogo em uma pasta separada. Para gerar outra versão depois deste exemplo, indique uma nova pasta fora do projeto, por exemplo `--out ../prototype-v2`. Preserve o conteúdo de qualquer entrega anterior. Para jogar, leve a pasta do jogo inteira. O jogo empacotado dispensa Node e o SDK. Consulte `LEIA-ME.txt` da versão gerada para localizar os saves.

## Exemplos e ferramentas

A partir de uma pasta de trabalho fora do kit, use nomes de destino novos.

```sh
ronin example copy shrine --out santuario
ronin --root santuario forge inspect --asset gate_frame --json
ronin --root santuario test --scenario complete_run --headless --json
cp -R "$RONIN_SDK/examples/lanterns" lanternas
ronin --root lanternas compile --json
ronin --root lanternas check --json
ronin --root lanternas test --scenario complete_run --headless --json
ronin --root lanternas build --target host --release --out dist --json
```

O comando `example copy` preserva o personagem e os demais recursos do Santuário. O nome da pasta de destino define o ID no projeto gerado. Para usar um replay gravado no projeto original, use `ronin example copy shrine --out courtyard` em uma pasta nova e mantenha o mesmo executável, a mesma configuração e a mesma revisão do conteúdo. Para editar outra cópia sem compartilhar o slot de save, prefira um nome novo como `santuario`.

O kit também contém as fontes, receitas, cenas, testes e dados preparados dos projetos `examples/courtyard` e `examples/lanterns`. Edite uma cópia. Consulte o [primeiro projeto](making-games.md), a [API TypeScript](../sdk/README.md), a [autoria no Forge](authoring.md) e os [contratos de agentes](agents.md). As definições da Engine ficam em `schemas/` e as do Forge em `schemas/forge/`.

Para MCP, configure o cliente local para executar o caminho absoluto de `bin/ronin` com `--root` seguido da pasta absoluta do projeto e `mcp --stdio`. Acrescente `--read-only` para consultas. O transporte termina quando a entrada fecha. O comando `ronin codex-config --root . --json` mostra uma configuração de exemplo. Os comandos de autoria e compilação pressupõem projetos confiáveis.

## Integridade, atualização e remoção

`manifest.json` contém a lista ordenada dos arquivos, tamanhos, condição de executável e hashes BLAKE3. `checksums.blake3` contém o hash desse manifesto. Para conferir a origem, compare o hash com o relatório externo da montagem. A verificação local detecta alterações de bytes e arquivos extras. Ela não autentica o autor. Consulte `LICENSE-STATUS.md`, `THIRD_PARTY_NOTICES.txt`, `bin/ronin-notices/`, `Ubuntu-Font.txt`, `notices/esbuild-runtime.txt` e as licenças em `tools/ts/node_modules/typescript` e `tools/ts/node_modules/esbuild` antes de considerar redistribuição.

Instale atualizações em uma nova pasta, altere o PATH da sessão e confira seus projetos. Para remover o kit, feche os processos do kit, encerre a sessão do Terminal e exclua somente a pasta da instalação. Jogos, fontes de trabalho e saves ficam separados.

## Reprodução pelo mantenedor

No workspace da Engine, use as dependências locais fixadas em `tools/ts/package-lock.json`. A montagem requer os módulos instalados com scripts npm desativados e o pacote nativo `@esbuild/darwin-arm64`. Execute `cargo xtask sdk` para validar uma montagem temporária do kit, `cargo xtask package-smoke` para testar a instalação ou `cargo xtask package` para montar `dist/RoninSDK`, `dist/Santuario` e `dist/Lanternas`.

O ensaio monta duas cópias com os mesmos binários, avisos e entradas, compara seus manifestos e valida os arquivos. Ele cria outro projeto em pasta temporária com espaços e Unicode, usa um HOME temporário e limita o PATH ao Node. O sandbox do macOS bloqueia a rede, o acesso ao checkout e a escrita no kit durante os comandos instalados. A prova inclui schemas, MCP, autoria, recompilação dos exemplos, teste de caminhada e build local. A seleção explícita de arquivos exclui caches, históricos e configurações do usuário. A busca por marcadores conhecidos de credenciais e caminhos pessoais é uma verificação adicional, sem garantia de detectar todo segredo possível.
