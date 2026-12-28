# ADR 0008 · Módulos e propriedade de sessões

O núcleo de simulação (`ronin-sim`, `ronin-world`, `ronin-core` e `ronin-assets`) depende apenas de bibliotecas de infraestrutura e do leitor do Forge. O adaptador `ronin-game` conecta os projetos e a VM à simulação. O player compõe os adaptadores de entrada, interface, áudio e renderização. Os jogos consomem a API pública. Exemplos e testes de integração podem depender do núcleo. Importar uma demonstração no núcleo inverte essa direção e acopla builds a conteúdo opcional.

## Execução nativa

O [exemplo de placar](../../crates/ronin-sim/examples/counter.rs) usa a API pública de [módulos](../../crates/ronin-sim/src/modules.rs). A cada mudança incompatível incremente a versão principal da API. O host exige a versão exata antes de iniciar. O número controla o protocolo de módulos Rust compilados junto com o host. A versão do SDK TypeScript é validada separadamente ao carregar o projeto.

1. Entregue uma simulação nova e um módulo a `ModuleSession::start`. Em `initialize`, agende trabalho e inscreva eventos por nome. Inscrições duplicadas são idempotentes.
2. `step` usa o mesmo passo fixo de 60 Hz e a mesma fila de comandos de `Simulation::step_with`. Guarde alterações reversíveis em `TickContext`. Efeitos externos ficam para depois do commit.
3. Antes de atualizar `PostPhysics`, o host entrega os eventos inscritos em ordem de prioridade, entidade e sequência. O conjunto entregue é fechado nesse ponto. Use `schedule` para disparar trabalho em um tick futuro. Um evento emitido durante a entrega não gera recursão.
4. `replace` inicia uma sessão candidata isolada. Uma falha encerra a candidata e preserva a simulação anterior com as inscrições intactas. A troca aceita ou a liberação da sessão chama `shutdown` e descarta a fila e as inscrições da sessão anterior. O encerramento deve aceitar inicialização parcial.

## Verificação sem janela

Execute em `engine/`. O teste de dependências também injeta em memória uma aresta proibida e verifica sua rejeição.

```sh
cargo build --locked --lib -p ronin-sim --no-default-features
cargo tree --locked -p ronin-sim -e normal
cargo test --locked -p ronin-sim --no-default-features
cargo run --locked -p ronin-sim --example counter
```
