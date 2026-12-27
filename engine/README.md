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
