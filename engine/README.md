# Ronin Engine

Execute os comandos a partir desta pasta. O workspace resolve o contrato e a fachada do [Ronin Forge](../README.md) no diretório pai.

```sh
cargo fetch --locked
cargo test --locked -p ronin-forge-bridge
cargo xtask verify-forge
cargo xtask inventory
```

A verificação cruza o relatório de transferência, as fontes de autoria e os dados de jogo em disco. O inventário apresenta as dependências resolvidas para o host. A compilação segue o toolchain fixado na raiz. Estes comandos usam CPU.

- [Contrato entre os dois projetos](docs/forge-contract.md)
- [Decisões do workspace](docs/adr/0001-workspace.md)
- [Marcos e evidências](docs/progress.md)
- [Procedimento de retomada](../docs/ronin-run.md)

## Simulação

Os testes locais de CPU ficam em [ci/cpu.sh](ci/cpu.sh). Os comandos usam o registro de componentes e a simulação reais.

```sh
cargo run --locked -p ronin-cli -- capabilities --json
cargo run --locked -p ronin-cli -- inspect --component Transform --json
cargo run --locked -p ronin-cli -- simulate --headless --ticks 184 --input examples/input.json --json
cargo xtask test-headless
```

Consulte a [troca de revisão](docs/assets.md) e a [decisão sobre ECS e tempo fixo](docs/adr/0002-headless.md).

## Projetos e cenas

```sh
cargo build --locked -p ronin-cli
target/debug/ronin new prototype --template third-person
target/debug/ronin check --root prototype
target/debug/ronin inspect --root examples/courtyard --scene courtyard --entity reward_chest --json
cargo xtask verify-schemas
```

O template `empty` abre um mundo sem entidades. `third-person` acrescenta jogador, câmera e iluminação. O [pátio](examples/courtyard) inclui as cenas `courtyard`, `locked_gate` e `narrow_gate`. Consulte o [mapa medido](../.ronin/evidence/E03/map.json). As coordenadas e as caixas envolventes estão em metros.

O formato de projeto usa [TOML](schemas/project.v1.json) e [manifesto de recursos](schemas/assets.v1.json). As [cenas](schemas/scene.v1.json) referenciam [prefabs](schemas/prefab.v1.json) pelo ID. O resolvedor aplica os valores padrão, a base, a variante e a instância. O campo `origins` de `inspect` preserva essa distinção. Remova ou redirecione todos os filhos e referências antes de excluir uma entidade. Um lote inválido mantém o mundo ativo e não sobrescreve a cena original. A migração de documentos v0 é feita em memória. Uma sessão editável de cena conserva até 32 revisões para desfazer.
