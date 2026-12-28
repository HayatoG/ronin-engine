# Ronin Engine 1.0.0-rc.1

A Ronin Engine combina um player em Rust com um SDK para escrever a lógica do jogo em TypeScript. A versão local para macOS em Apple Silicon inclui dois jogos independentes e um kit de criação. O [Ronin Forge 1.0.0](../README.md) cria e verifica os modelos que a Engine carrega.

[Jogar](#jogar) · [Criar seu primeiro jogo](docs/quickstart.md) · [Compilar a Engine](#desenvolver-a-engine) · [♥ Apoiar no GitHub Sponsors](https://github.com/sponsors/HayatoG)

## Interface do player

Estas capturas mostram os dois jogos em execução. O [`ronin-ui`](crates/ronin-ui/) desenha os menus, os objetivos e o inventário de cada jogo.

| Santuário do Ronin | A Vigília das Lanternas |
|:---:|:---:|
| ![Menu inicial com Iniciar jornada selecionado diante do portão](../docs/images/courtyard-menu.webp) | ![Menu inicial com Jogar selecionado no jardim ao entardecer](docs/screenshots/lanterns-menu.webp) |
| ![Chave no inventário e indicação de pressionar E para destrancar o portão](docs/screenshots/courtyard-hud.webp) | ![Uma lanterna no inventário e indicação de recolher a lanterna de Maré](../docs/images/lanterns-hud.webp) |
| ![Menu de pausa com o objetivo de levar o selo ao altar e opções para salvar e carregar a partida](docs/screenshots/courtyard-pause.webp) | ![Tela de vitória após recolher as três lanternas, com opções de reiniciar e sair](docs/screenshots/lanterns-victory.webp) |

Para editar cenas, use a [linha de comando](docs/cli.md) ou o [MCP](docs/agents.md). O editor gráfico [Ronin Studio](../docs/ronin-2/S00.md) está previsto para a versão 2.0.

## Jogar

Se você clonou o repositório, [compile os jogos](#desenvolver-a-engine) para criar a pasta `dist/`. Abra o Terminal na pasta `engine/` e escolha um comando. Quem recebeu um arquivo compactado pode extrair a pasta inteira e executar `./ronin-player` nela.

| Jogo | Comando | Objetivo |
|---|---|---|
| [Santuário do Ronin](examples/courtyard/game-spec.md) | `./dist/Santuario/ronin-player` | Pegue a chave, abra o portão, encontre o selo no baú e leve-o ao altar. |
| [A Vigília das Lanternas](examples/lanterns/game-spec.md) | `./dist/Lanternas/ronin-player` | Percorra o jardim ao entardecer e recolha as três lanternas. |

Pressione **Enter** para começar. Mova-se com **WASD**, oriente a câmera com o mouse e interaja com **E**. **Esc** abre o menu, **R** reinicia. Se o dispositivo de áudio estiver indisponível, acrescente `--silent`. Cada pasta inclui um `LEIA-ME.txt` com a localização do save e instruções de remoção.

## Criar e testar

- [Primeiro jogo em cinco minutos](docs/quickstart.md) e [instalação do kit](docs/kit.md). O SDK vem em `dist/RoninSDK`. A autoria TypeScript usa Node no PATH.
- [Primeiros passos para agentes](docs/agent-start.md), [CLI](docs/cli.md), [API TypeScript](sdk/README.md), [schemas v1](schemas/) e [MCP e RPC local](docs/agents.md).
- [Do modelo básico à primeira partida](docs/making-games.md), [autoria pelo Forge](docs/authoring.md), [replays](docs/replay.md), [observação espacial](docs/observation.md) e [regressão](docs/qa.md).
- [Como reproduzir a criação por um agente](docs/challenge.md) e [como empacotar um jogo](docs/package.md).

## Desenvolver a Engine

O workspace usa as bibliotecas do diretório pai por caminho relativo. Consulte a [política de dependências](docs/dependencies.md) para os requisitos do host. Em um checkout novo, as pastas de distribuição e os módulos npm precisam ser reconstruídos. Execute os comandos a partir de `engine/`.

```sh
cargo fetch --locked
(cd tools/ts && npm ci --ignore-scripts --no-audit --no-fund)
sh ci/cpu.sh
cargo xtask test-script
cargo xtask test-agent
cargo xtask test-docs
cargo xtask test-replay
cargo xtask test-render
cargo xtask package-smoke
cargo xtask package
```

O [job CPU](ci/cpu.sh) verifica inclusive o contrato do Forge. Os testes de renderização, de empacotamento e os ensaios nativos precisam dos recursos do host. `cargo xtask package` cria a entrega e recusa sobrescrever arquivos anteriores. Para outra montagem use `RONIN_DIST=target/outra-versao cargo xtask package` em uma pasta nova. A geração dos avisos requer Python 3.11 ou posterior. O [teste dos arquivos entregues](ci/candidate.py) compara exatamente os arquivos originais de E17 com o relatório salvo.

- [Contrato do Forge](docs/forge-contract.md), [decisões de arquitetura](docs/adr/), [migrações](docs/migrations.md) e [limitações](docs/limitations.md).
- [Como medir](docs/profiling.md), [resultados](docs/performance-results.md) e [trabalhos isolados](docs/jobs.md).
- [Registro da Engine](docs/progress.md), [registro do Forge](../docs/progress.md) e [retomada pelo cursor](../docs/ronin-run.md).

## Licença

Para o material original do Ronin, escolha [MIT](../LICENSE-MIT) ou [Apache-2.0](../LICENSE-APACHE). Você pode desenvolver e vender um jogo de código fechado. Preserve os avisos aplicáveis ao player e às partes do SDK ou dos exemplos distribuídas com o jogo. Consulte o [escopo](../LICENSE-STATUS.md), as [dependências](docs/dependencies.md) e a [preparação da abertura](../docs/open-source.md).

[Relatório da entrega](docs/release.md) · [Plano da versão 2.0](../docs/ronin-2/README.md) · [Como contribuir](../CONTRIBUTING.md) · [Segurança](../SECURITY.md)
