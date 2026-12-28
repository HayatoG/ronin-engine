# Distribuição local para macOS arm64

## Montar um jogo

No terminal do projeto, com o [SDK instalado](kit.md) e Node no PATH, execute os comandos abaixo. O diretório de destino é relativo ao terminal. Escolha uma pasta nova ou vazia. Dentro do projeto, a saída fica em `dist` ou em uma subpasta dela. Depois de instalar um jogo, use uma pasta irmã para as próximas versões.

```sh
ronin check --json
ronin build --target host --release --game-version 1.0.0 --out dist/v1 --json
./dist/v1/ronin-player
```

O nome lógico do projeto identifica o local do save. A versão de entrega tem três inteiros separados por pontos. A omissão de `--game-version` escolhe 1.0.0. Para atualizar mantendo o mesmo jogo, repita com `--game-version 1.0.1 --out dist/v2`. Não altere o ID, o script, a cena nem os assets para reproduzir a prova de compatibilidade. A gravação anterior fica em `~/Library/Application Support/Ronin/<id>/save.json`. O slot também pode ter uma cópia `.bak`.

Compartilhe internamente a pasta completa. O executável usa o conteúdo ao lado dele. Um jogador não precisa instalar o SDK nem a cadeia de compilação. O arquivo `LEIA-ME.txt` explica os controles, a atualização e a remoção. A distribuição não tem instalador, assinatura de distribuição ou notarização. Os recursos de exemplo estão identificados para uso local. A revisão das atribuições e dos direitos de distribuição permanece pendente antes de qualquer lançamento público.

## Rotas entre cenas

Cada chave em `routes` nomeia uma ação de entrada. A primeira pressão ativa a rota da cena atual. Solte a ação antes de usá-la novamente. Duas rotas simultâneas da mesma cena geram `E_ROUTE`. O ponto de chegada usa metros nas coordenadas locais de `player`.

```toml
[routes.enter]
from = "village"
to = "house"
spawn = [1.0, 0.0, 2.0]

[routes.leave]
from = "house"
to = "village"
spawn = [-1.0, 0.0, 3.0]
```

No código nativo, `game.prepare_transition("enter")?` carrega o destino e suspende o acesso mutável à origem. Use `activate()` para trocar de mundo e liberar o anterior. Use `cancel()` ou descarte o objeto para manter a origem. Em `Game::step` a troca só é publicada se o primeiro tick do destino também funcionar. A preparação jamais grava o slot.

O inventário, as flags, os valores de `ctx.state`, o relógio, as sequências aleatórias e as bordas de entrada acompanham o jogador. Cada cena recria suas entidades, física, temporizadores, clipes e eventos locais. Replays registram chegadas em `routed` sem reiniciar o relógio. A gravação comum em `scenes` mantém o reinício explícito do jogo.

## Conteúdo e verificação

A operação de build valida o projeto e os pares de GLB e manifesto, resolve a cena inicial, os destinos alcançáveis e os prefabs e seleciona as dependências de cada componente Renderable. Para cada recurso selecionado, refaz o bake pelo Forge e compara com o par de runtime. Publica apenas as cópias verificadas, com os mesmos IDs de parte e colisores. O campo source do inventário instalado passa a indicar o próprio GLB. Cenários de teste, cenas sem rota, receitas, cache, histórico, ferramentas e fontes TypeScript ficam fora do jogo.

A compilação estrita valida os imports e gera um script JS para a VM, sem mapa de origem. Qualquer dado inserido diretamente na lógica distribuída pode ser lido pelo destinatário. Nunca inclua segredos no código, nos recursos ou nos textos. O pacote suporta os projetos TypeScript do SDK. Extensões Rust exigem trabalho nativo separado.

A publicação ocorre em uma pasta temporária no volume de destino. Antes de expor o pacote, o processo verifica os arquivos, recarrega as cenas, compara as entidades e executa um tick com a VM. O manifesto externo lista versão, host e caminhos com tamanhos e hashes BLAKE3. A linha em `checksums.blake3` confere os bytes do manifesto. O player confere o conjunto antes de carregar o script. Um arquivo em falta produz `E_PACKAGE_MISSING` e uma alteração incorreta de bytes produz `E_PACKAGE_INTEGRITY`. Os hashes locais detectam alterações acidentais. Para conferir a origem, use também um hash externo obtido de quem entregou o arquivo.

## Avisos que acompanham o jogo

`LICENCAS.txt` reúne as declarações de cada recurso usado e os textos MIT e Apache-2.0 do Ronin. A escolha entre essas duas licenças cobre os componentes originais da engine e dos exemplos. O autor do jogo define os termos das próprias criações. Confira os direitos e as atribuições dos recursos importados antes de distribuir. Uma entrada `LicenseRef-Ronin-Local` indica que falta declarar os termos de redistribuição.

Mantenha `THIRD_PARTY_NOTICES.txt` e `Ubuntu-Font.txt` junto ao player. Confira também os avisos exigidos pelo conteúdo adicionado ao jogo. A geração de uma pasta íntegra não comprova a titularidade dos recursos. Evite editar os arquivos depois de selar o pacote. Para mudar o conteúdo, gere uma nova entrega.

## Agentes

Consulte `ronin schema ronin_build --json` e `ronin schema distribution --json`. No MCP, leia a revisão atual com `ronin_project`, depois envie `ronin_build` com `request_id`, `project_id`, `expected_revision` e, se desejar, `game_version`. O servidor grava em `dist/<request_id>`. O cliente não escolhe outro caminho. Uma repetição idêntica na sessão devolve o recibo enquanto ele estiver disponível. Mesmo após expirar o recibo, a pasta ocupada impede sobrescrita. O servidor em leitura não oferece a operação.

## Manutenção no checkout da Engine

```sh
cargo xtask host-tools
cargo xtask verify-schemas
cargo xtask package-smoke
cargo xtask package
```

A primeira tarefa recompila as ferramentas de host com os caminhos de origem remapeados. A geração dos avisos usa a biblioteca padrão de Python 3.11 ou posterior e arquivos locais verificados com o lockfile. Os suplementos em `notices/upstream` incluem o índice com URL, revisão e checksum. O relatório marca os textos suplementares que ainda exigem revisão. As tarefas seguintes exercitam a [prova offline](package-test.md), o mesmo manifesto pela CLI e pelo MCP e a reconstrução com o SDK instalado.

O último comando produz as pastas `Santuario`, `Lanternas` e `RoninSDK`, três arquivos tar.gz com checksums e o relatório `release.json` em `engine/dist`. Extrai e revalida cada arquivo em diretório temporário. Para manter uma versão anterior, use por exemplo `RONIN_DIST=target/candidato-b cargo xtask package`. O comando recusa substituir arquivos de entrega existentes.
